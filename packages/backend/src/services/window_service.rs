//! Window issuance, renewal and holder storage.
//!
//! Only a node holding the Space's `K` signing material issues: it resolves `K`
//! from the writable iroh-docs capability it holds for the Space, certifies its
//! own endpoint key with it and signs every window with that key. A node that
//! holds only a read capability issues nothing, which is what makes an
//! accidental issuance on a joiner impossible rather than merely unused.
//!
//! Renewal is idempotent per `(grant_id, epoch, cycle)`: the second request for
//! the same cycle returns the set already issued, and concurrent renewals
//! serialize on the grant.
//!
//! Spec: specs/authorization.md § "Space Control Plane"

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};
use iroh::{EndpointId, SecretKey};
use iroh_docs::Capability;
use iroh_docs::api::DocsApi;
use iroh_docs::api::protocol::{AddrInfoOptions, ShareMode};
use tokio::sync::{Mutex as AsyncMutex, MutexGuard as AsyncMutexGuard};

use crate::backoff::Jitter;
use crate::domain::grant_reducer::{GrantEvent, GrantState};
use crate::services::join_service::{NEIGHBOR_REDIAL_INITIAL, redial_wait};
use crate::store::ticket_store::SqliteTicketStore;
use crate::store::window_store::{GrantRecord, grant_id_hex, grant_key};
use kinhive_protocol::{
    DeviceCertificate, OwnedWindow, OwnedWindowBody, ScopeEntry, WINDOW_VERSION, WindowError,
    WindowRights, WriteScope, sign_window,
};

/// The default window lifetime: the P-CAP-24 default of three months, read as
/// ninety days. A grant whose entitlement expires sooner caps its windows at
/// that date.
pub const WINDOW_LIFETIME_SECS: u64 = 90 * 24 * 60 * 60;

/// The second, in Unix time.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// A fresh 16-byte identifier for a grant, a line or a window.
pub fn new_id_16() -> [u8; 16] {
    let uuid = uuid::Uuid::new_v4();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(uuid.as_bytes());
    bytes
}

/// A fresh grant id in the record's hex form.
pub fn new_grant_id() -> String {
    grant_id_hex(&new_id_16())
}

/// The iroh-docs handle plus the node's own signing key.
pub struct IssuerContext<'a> {
    pub store: &'a SqliteTicketStore,
    pub docs: &'a DocsApi,
    pub device: &'a SecretKey,
}

// ── Per-grant locks ──────────────────────────────────────────────────────────

type Entries = Mutex<HashMap<String, Weak<GrantLock>>>;

/// Per-grant issue locks whose registry entries disappear once idle.
#[derive(Clone, Default)]
pub struct GrantLocks {
    entries: Arc<Entries>,
}

pub struct GrantLock {
    lock: AsyncMutex<()>,
    entries: Arc<Entries>,
    grant_id: String,
}

impl Drop for GrantLock {
    fn drop(&mut self) {
        let mut entries = lock_entries(&self.entries);
        let registered = entries
            .get(&self.grant_id)
            .is_some_and(|weak| std::ptr::eq(weak.as_ptr(), self as *const Self));
        if registered {
            entries.remove(&self.grant_id);
        }
    }
}

fn lock_entries(entries: &Entries) -> MutexGuard<'_, HashMap<String, Weak<GrantLock>>> {
    entries
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl GrantLocks {
    /// Lock handle for `grant_id`, created when no request holds one.
    pub fn acquire(&self, grant_id: &str) -> Arc<GrantLock> {
        let mut entries = lock_entries(&self.entries);
        if let Some(held) = entries.get(grant_id).and_then(Weak::upgrade) {
            return held;
        }
        let lock = Arc::new(GrantLock {
            lock: AsyncMutex::new(()),
            entries: self.entries.clone(),
            grant_id: grant_id.to_owned(),
        });
        entries.insert(grant_id.to_owned(), Arc::downgrade(&lock));
        lock
    }

    /// Number of grants with an issue lock alive.
    pub fn count(&self) -> usize {
        lock_entries(&self.entries).len()
    }
}

impl GrantLock {
    /// Wait for the per-grant critical section.
    pub async fn lock(&self) -> AsyncMutexGuard<'_, ()> {
        self.lock.lock().await
    }
}

/// The Space's signing material, when this node holds the writable capability.
///
/// `K` is the namespace secret. iroh-docs exposes it only through a write-mode
/// ticket, so the ticket is minted and its capability read back; a read-only
/// replica yields `None`.
pub async fn space_signing_key(docs: &DocsApi, share_id: &str) -> Result<Option<SecretKey>> {
    let space = crate::domain::space::SpaceId::from_str(share_id)
        .map_err(|_| anyhow!("invalid share id {share_id}"))?;
    let Some(doc) = docs
        .open(crate::doc_keys::namespace_from_space_id(space))
        .await?
    else {
        return Ok(None);
    };
    // A read-only replica refuses a write-mode ticket; that is this node not
    // holding `K`, not a failure to report.
    let Ok(ticket) = doc.share(ShareMode::Write, AddrInfoOptions::Id).await else {
        tracing::debug!(
            share_id,
            "no write capability for the Space; issuing nothing"
        );
        return Ok(None);
    };
    let Capability::Write(secret) = &ticket.capability else {
        return Ok(None);
    };
    Ok(Some(SecretKey::from_bytes(&secret.to_bytes())))
}

// ── Issuance ─────────────────────────────────────────────────────────────────

fn rights_for(capability: &str) -> WindowRights {
    match capability {
        "Write" | "write" => WindowRights::fetch_read_write(),
        "Fetch" | "fetch" => WindowRights::fetch(),
        _ => WindowRights::fetch_read(),
    }
}

fn scope_for(capability: &str) -> Option<WriteScope> {
    match capability {
        "Write" | "write" => Some(
            WriteScope::new(vec![ScopeEntry::whole_space()])
                .expect("the whole-Space scope is one valid entry"),
        ),
        _ => None,
    }
}

/// The second a window issued now expires at.
fn expiry_at(now: u64, entitlement_expiry: Option<&str>) -> u64 {
    let default = now.saturating_add(WINDOW_LIFETIME_SECS);
    match entitlement_expiry
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .map(|date| date.timestamp().max(0) as u64)
    {
        Some(policy) => default.min(policy),
        None => default,
    }
}

fn certificate_for(state: &GrantState) -> Option<DeviceCertificate> {
    state.certificate.clone()
}

/// Builds and signs one window of `grant`.
#[allow(clippy::too_many_arguments)]
fn mint_window(
    space: crate::domain::space::SpaceId,
    grant: &GrantRecord,
    certificate: &DeviceCertificate,
    line_id: [u8; 16],
    cycle: u64,
    predecessor: Option<[u8; 16]>,
    not_before: u64,
    expiry: u64,
    capability_id: [u8; 16],
    device: &SecretKey,
) -> Result<OwnedWindow, WindowError> {
    let holder =
        EndpointId::from_str(&grant.state.node_id).map_err(|_| WindowError::HolderMismatch)?;
    let grant_id = grant.grant_key().ok_or(WindowError::UnknownGrant)?;
    let body = OwnedWindowBody {
        version: WINDOW_VERSION,
        anchor: kinhive_protocol::SpaceId::from_bytes(space.to_bytes()),
        certificate: certificate.clone(),
        holder,
        rights: rights_for(&grant.state.capability),
        write_scope: scope_for(&grant.state.capability),
        not_before,
        expiry,
        capability_id,
        line_id,
        grant_id,
        cycle,
        epoch: grant.state.epoch,
        predecessor,
        extension: None,
    };
    sign_window(body, device)
}

/// The policy date for a grant's windows: the entitlement's expiry, when known.
pub async fn entitlement_expiry(
    store: &SqliteTicketStore,
    entitlement_id: Option<&str>,
) -> Option<String> {
    let entitlement_id = entitlement_id?;
    store
        .projected_entitlement_by_id(entitlement_id)
        .await
        .ok()
        .flatten()
        .and_then(|entitlement| entitlement.expires_at)
}

/// Issues the cycle-0 window of a grant, once.
///
/// Returns the cycle-0 window when the grant already has one, `None` when this
/// node cannot issue (no `K`, no grant record), and an error when the batch
/// could not be persisted. The certificate and the window land in one batch.
pub async fn ensure_cycle_zero(
    ctx: &IssuerContext<'_>,
    locks: &GrantLocks,
    grant: &GrantRecord,
    now: u64,
) -> Result<Option<OwnedWindow>> {
    let lock = locks.acquire(&grant.grant_id);
    let _guard = lock.lock().await;
    let Some(mut record) = ctx.store.materialize_grant(&grant.grant_id).await? else {
        return Ok(None);
    };
    if record.state.is_closed() {
        return Ok(None);
    }
    let lines = record.state.line_ids();
    if let Some(line_id) = lines.first()
        && let Some(existing) = record.state.window_at(line_id, 0)
    {
        return Ok(Some(existing.clone()));
    }
    let Some(shot) = mint_first(ctx, &mut record, now).await? else {
        return Ok(None);
    };
    Ok(Some(shot))
}

/// Issues the cycle-0 window of a grant with the Space signing key given —
/// the v2 Spaces path, whose `K` is stored in the key store, not a docs
/// namespace.
pub async fn ensure_cycle_zero_with_key(
    ctx: &IssuerContext<'_>,
    locks: &GrantLocks,
    grant: &GrantRecord,
    key: SecretKey,
    now: u64,
) -> Result<Option<OwnedWindow>> {
    let lock = locks.acquire(&grant.grant_id);
    let _guard = lock.lock().await;
    let Some(mut record) = ctx.store.materialize_grant(&grant.grant_id).await? else {
        return Ok(None);
    };
    if record.state.is_closed() {
        return Ok(None);
    }
    let lines = record.state.line_ids();
    if let Some(line_id) = lines.first()
        && let Some(existing) = record.state.window_at(line_id, 0)
    {
        return Ok(Some(existing.clone()));
    }
    let Some(shot) = mint_first_with_key(ctx, &mut record, now, key).await? else {
        return Ok(None);
    };
    Ok(Some(shot))
}

async fn mint_first(
    ctx: &IssuerContext<'_>,
    record: &mut GrantRecord,
    now: u64,
) -> Result<Option<OwnedWindow>> {
    let Some(key) = space_signing_key(ctx.docs, &record.state.share_id).await? else {
        return Ok(None);
    };
    mint_first_with_key(ctx, record, now, key).await
}

async fn mint_first_with_key(
    ctx: &IssuerContext<'_>,
    record: &mut GrantRecord,
    now: u64,
    key: SecretKey,
) -> Result<Option<OwnedWindow>> {
    let space = crate::domain::space::SpaceId::from_str(&record.state.share_id)
        .map_err(|_| anyhow!("invalid share id"))?;
    let mut events = Vec::new();
    let certificate = match certificate_for(&record.state) {
        Some(certificate) => certificate,
        None => {
            let certificate = DeviceCertificate::issue(&key, ctx.device, new_id_16().to_vec())?;
            events.push(grant_event(
                &record.grant_id,
                GrantEvent::DeviceCertified {
                    certificate: certificate.clone(),
                },
            ));
            certificate
        }
    };
    let expiry = expiry_at(
        now,
        entitlement_expiry(ctx.store, record.state.entitlement_id.as_deref())
            .await
            .as_deref(),
    );
    let window = mint_window(
        space,
        record,
        &certificate,
        new_id_16(),
        0,
        None,
        now,
        expiry,
        new_id_16(),
        ctx.device,
    )?;
    events.push(grant_event(
        &record.grant_id,
        GrantEvent::WindowIssued {
            window: window.clone(),
        },
    ));
    crate::store::event_emitter::emit_strict(ctx.store, &events)
        .await
        .context("persist the cycle-0 window")?;
    Ok(Some(window))
}

/// Renews the line of the presented window: the grant's line set at the next
/// cycle, issuing it once.
///
/// `Ok(None)` means the presented window names no line of a live grant on this
/// node; the caller refuses it like any other invalid proof.
pub async fn renew(
    ctx: &IssuerContext<'_>,
    locks: &GrantLocks,
    presented: &OwnedWindow,
    now: u64,
) -> Result<Option<Vec<OwnedWindow>>> {
    renew_inner(ctx, locks, presented, None, now).await
}

/// Renews the line of the presented window with the Space signing key given —
/// the v2 Spaces path.
pub async fn renew_with_key(
    ctx: &IssuerContext<'_>,
    locks: &GrantLocks,
    presented: &OwnedWindow,
    key: SecretKey,
    now: u64,
) -> Result<Option<Vec<OwnedWindow>>> {
    renew_inner(ctx, locks, presented, Some(key), now).await
}

async fn renew_inner(
    ctx: &IssuerContext<'_>,
    locks: &GrantLocks,
    presented: &OwnedWindow,
    key_override: Option<SecretKey>,
    now: u64,
) -> Result<Option<Vec<OwnedWindow>>> {
    let grant_id = grant_id_hex(&presented.body().grant_id);
    let lock = locks.acquire(&grant_id);
    let _guard = lock.lock().await;
    let Some(mut record) = ctx.store.materialize_grant(&grant_id).await? else {
        return Ok(None);
    };
    let body = presented.body();
    if record.state.is_closed() || record.state.epoch != body.epoch {
        return Ok(None);
    }
    if record.state.window_at(&body.line_id, body.cycle).is_none() {
        return Ok(None);
    }
    let next = body.cycle.saturating_add(1);
    let existing = line_set_at(&record, next);
    if !existing.is_empty() {
        return Ok(Some(existing));
    }
    if now >= body.expiry {
        return Ok(None);
    }
    let key = match key_override {
        Some(key) => Some(key),
        None => space_signing_key(ctx.docs, &record.state.share_id).await?,
    };
    if key.is_none() {
        return Ok(None);
    }
    let space = crate::domain::space::SpaceId::from_str(&record.state.share_id)
        .map_err(|_| anyhow!("invalid share id"))?;
    let Some(certificate) = certificate_for(&record.state) else {
        return Ok(None);
    };
    let expiry = expiry_at(
        now,
        entitlement_expiry(ctx.store, record.state.entitlement_id.as_deref())
            .await
            .as_deref(),
    );
    let mut events = Vec::new();
    let mut issued = Vec::new();
    for line_id in record.state.line_ids() {
        let predecessor = record
            .state
            .window_at(&line_id, body.cycle)
            .map(|window| window.body().capability_id);
        let window = mint_window(
            space,
            &record,
            &certificate,
            line_id,
            next,
            predecessor,
            now,
            expiry,
            new_id_16(),
            ctx.device,
        )?;
        events.push(grant_event(
            &record.grant_id,
            GrantEvent::WindowIssued {
                window: window.clone(),
            },
        ));
        issued.push(window);
    }
    if issued.is_empty() {
        return Ok(None);
    }
    crate::store::event_emitter::emit_strict(ctx.store, &events)
        .await
        .context("persist the renewed line set")?;
    record.state.windows.extend(issued.iter().cloned());
    Ok(Some(issued))
}

/// The grant's whole line set at `cycle`, empty when it was not issued.
pub fn line_set_at(record: &GrantRecord, cycle: u64) -> Vec<OwnedWindow> {
    record
        .state
        .line_ids()
        .into_iter()
        .filter_map(|line_id| record.state.window_at(&line_id, cycle).cloned())
        .collect()
}

/// The newest window of a grant's lines, by cycle.
pub async fn newest_window(
    store: &SqliteTicketStore,
    grant_id: &str,
) -> Result<Option<OwnedWindow>> {
    let Some(record) = store.materialize_grant(grant_id).await? else {
        return Ok(None);
    };
    Ok(record
        .state
        .line_ids()
        .into_iter()
        .filter_map(|line_id| record.state.newest_window(&line_id).cloned())
        .max_by_key(|window| window.body().cycle))
}

/// Appends a window this node received to its own event store.
pub async fn store_holder_window(store: &SqliteTicketStore, window: &OwnedWindow) -> Result<()> {
    crate::store::event_emitter::emit_strict(
        store,
        &[grant_event(
            &grant_id_hex(&window.body().grant_id),
            GrantEvent::WindowIssued {
                window: window.clone(),
            },
        )],
    )
    .await
    .context("persist the received window")
}

/// The second at which a holder renews a window: its two-thirds point.
pub fn renewal_due_at(window: &OwnedWindow) -> u64 {
    let body = window.body();
    let span = body.expiry.saturating_sub(body.not_before);
    body.not_before.saturating_add(span.saturating_mul(2) / 3)
}

/// Whether a held window is due for renewal at `now`.
pub fn renewal_is_due(window: &OwnedWindow, now: u64) -> bool {
    now >= renewal_due_at(window)
}

/// Wait before the next renewal attempt, on the existing jittered ladder.
pub fn renewal_retry_wait(attempt: u32, jitter: &mut Jitter) -> Duration {
    let mut base = NEIGHBOR_REDIAL_INITIAL;
    for _ in 0..attempt.min(8) {
        base = base.saturating_mul(2);
    }
    base = base.min(crate::services::join_service::NEIGHBOR_REDIAL_MAX);
    redial_wait(base, jitter.sample())
}

/// A per-node jitter stream for renewal retries.
pub fn renewal_jitter(salt: &str) -> Jitter {
    Jitter::for_task(crate::backoff::seed_from_key(salt))
}

/// The grant event envelope for one grant.
pub fn grant_event(grant_id: &str, event: GrantEvent) -> crate::domain::events::DomainEvent {
    crate::domain::events::DomainEvent::Grant {
        grant_id: grant_id.to_owned(),
        event,
    }
}

/// Registers a grant's epoch in the deny snapshot after its creation batch
/// committed.
pub fn register_grant(
    deny: &crate::store::deny_snapshot::DenySnapshot,
    grant_id: &str,
    epoch: u64,
) {
    if let Some(key) = grant_key(grant_id) {
        deny.open_grant(key, epoch);
    }
}
