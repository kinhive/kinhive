//! The key service: K1 release, K2 envelopes, rotation and purge.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use iroh::{EndpointId, SecretKey};
use iroh_blobs::api::TempTag;
use kinhive_protocol::{
    KeyEnvelope, KeyReleaseResponse, OwnedWindow, Right, SpaceId, envelope_lookup, open_epoch_key,
    seal_epoch_key,
};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::config::AppConfig;
use crate::domain::events::DomainEvent;
use crate::domain::space_v2_reducer::V2Event;
use crate::services::revocation_service::GrantRemoval;
use crate::store::event_emitter::v2_event;

use super::{RotationApply, random_key, store_blob};

/// Version of the K2 envelope-set blob.
pub const ENVELOPE_SET_VERSION: u8 = 1;

/// The K2 envelope set of one key epoch: one envelope per Read holder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvelopeSet {
    pub version: u8,
    pub epoch: u64,
    pub envelopes: Vec<KeyEnvelope>,
}

/// Whether a scheduled rotation is due for a Space.
///
/// A `None` interval ships the mechanism disabled.
pub fn scheduled_rotation_due(config: &AppConfig, last_rotation_at: u64, now: u64) -> bool {
    match config.space_v2_rotation_interval_secs {
        Some(interval) if interval > 0 => now >= last_rotation_at.saturating_add(interval),
        _ => false,
    }
}

impl super::SpaceV2Service {
    /// Whether the device that signed `window` is an owner device in standing.
    ///
    /// Rung 4 has one owner device: the device holding the live term. It is
    /// always in standing and releases; any other device is refused.
    pub fn owner_device_in_standing(&self, space_id: &str, window: &OwnedWindow) -> bool {
        let Some(space) = self.space(space_id) else {
            return false;
        };
        let Some(term_certificate) = &space.state.term_certificate else {
            return false;
        };
        let device = window.body().certificate.device;
        if term_certificate.body().device != device {
            return false;
        }
        let space_key = space_id.parse::<SpaceId>();
        if let Ok(space_key) = space_key {
            let hash = kinhive_protocol::deny_node_hash(&space_key, &device);
            if space.state.denied_nodes().contains(&hash) {
                return false;
            }
        }
        true
    }

    /// K1 release: returns the current key epoch's number and key to a Read
    /// holder whose issuing device is an owner device in standing.
    ///
    /// The release is recorded as an event and the returned key is the current
    /// epoch only; an older epoch is never released.
    pub async fn release_current_epoch(
        &self,
        space_id: &str,
        window: &OwnedWindow,
        now: u64,
    ) -> Result<Option<KeyReleaseResponse>> {
        let Some(projected) = self.space_state(space_id).await? else {
            return Ok(None);
        };
        if !projected.is_v2() || projected.purged {
            return Ok(None);
        }
        if !window.body().rights.contains(Right::Read) {
            return Ok(None);
        }
        if !self.owner_device_in_standing(space_id, window) {
            return Ok(None);
        }
        let Some(head) = projected.latest_head() else {
            return Ok(None);
        };
        if head
            .body()
            .denied_grants
            .as_slice()
            .contains(&window.body().grant_id)
        {
            return Ok(None);
        }
        let epoch = head.body().key_epoch;
        let Some(key) = self.keys.epoch_key(space_id, epoch)? else {
            return Ok(None);
        };
        let grant_id = crate::store::window_store::grant_id_hex(&window.body().grant_id);
        self.emit(
            space_id,
            &[V2Event::KeyReleased {
                grant_id,
                epoch,
                holder: window.body().holder.to_string(),
            }],
        )
        .await?;
        let _ = now;
        Ok(Some(KeyReleaseResponse { epoch, key }))
    }

    /// Mints a cycle-0 window carrying `{Fetch}` only for `holder`: the
    /// service-layer Fetch-only grant level of an owned v2 Space.
    pub async fn mint_fetch_only_window(
        state: &Arc<AppState>,
        space_id: &str,
        holder: EndpointId,
    ) -> Result<OwnedWindow> {
        let service = &state.space_v2;
        let grant_id = crate::services::window_service::new_grant_id();
        let created = crate::domain::grant_reducer::GrantEvent::Created {
            node_id: holder.to_string(),
            share_id: space_id.to_owned(),
            capability: "Fetch".to_owned(),
            entitlement_id: None,
            epoch: 0,
            write_scope: None,
        };
        crate::store::event_emitter::emit_strict(
            &state.ticket_store,
            &[crate::services::window_service::grant_event(
                &grant_id, created,
            )],
        )
        .await
        .context("persist the fetch-only grant")?;
        crate::services::window_service::register_grant(&state.deny_snapshot, &grant_id, 0);
        let record = state
            .ticket_store
            .materialize_grant(&grant_id)
            .await?
            .ok_or_else(|| anyhow!("fetch-only grant record missing"))?;
        let key = service
            .k_secret(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no owner key material"))?;
        let now = crate::services::window_service::now_secs();
        let context = crate::services::window_service::IssuerContext {
            store: &state.ticket_store,
            docs: &state.docs,
            device: state.endpoint.secret_key(),
        };
        crate::services::window_service::ensure_cycle_zero_with_key(
            &context,
            &state.grant_locks,
            &record,
            key,
            now,
        )
        .await?
        .ok_or_else(|| anyhow!("fetch-only window issuance returned no window"))
    }

    /// Switches the K2 envelope option for a Space.
    pub async fn set_k2(&self, space_id: &str, enabled: bool) -> Result<()> {
        self.emit(space_id, &[V2Event::K2Toggled { enabled }])
            .await?;
        self.with_space(space_id, |slot| {
            slot.state.k2 = enabled;
        });
        Ok(())
    }

    /// Seals the current epoch key for each holder and publishes the envelope
    /// set as a blob whose hash the next head carries in `envelopes`.
    ///
    /// Returns the envelope-set blob hash.
    pub async fn publish_envelopes(
        state: &AppState,
        space_id: &str,
        holders: &[EndpointId],
        now: u64,
    ) -> Result<[u8; 32]> {
        let _guard = state.space_v2.lock_sequencer(space_id).await;
        let service = &state.space_v2;
        let space_key: SpaceId = space_id.parse()?;
        let projected = service
            .space_state(space_id)
            .await?
            .ok_or_else(|| anyhow!("space {space_id} has no state"))?;
        let latest = projected
            .latest_head()
            .cloned()
            .ok_or_else(|| anyhow!("space {space_id} has no head"))?;
        let keys = service
            .keys
            .load_space(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no owner key material"))?;
        let epoch = latest.body().key_epoch;
        let epoch_key = keys
            .epoch_keys
            .get(&epoch)
            .copied()
            .ok_or_else(|| anyhow!("key store holds no key for head epoch {epoch}"))?;
        let mut envelopes = Vec::with_capacity(holders.len());
        let mut sealed_events = Vec::new();
        for holder in holders {
            let ephemeral = random_key();
            let nonce_bytes = random_key();
            let mut nonce = [0u8; 12];
            nonce.copy_from_slice(&nonce_bytes[..12]);
            let envelope = seal_epoch_key(&space_key, &epoch_key, holder, &ephemeral, nonce)?;
            let lookup = hex::encode(envelope_lookup(&space_key, holder));
            sealed_events.push(V2Event::EnvelopeSealed { epoch, lookup });
            envelopes.push(envelope);
        }
        let set = EnvelopeSet {
            version: ENVELOPE_SET_VERSION,
            epoch,
            envelopes,
        };
        let bytes = postcard::to_stdvec(&set).context("encode envelope set")?;
        let (blob_hash, _envelope_tag) = store_blob(state, space_id, bytes).await?;
        let device = state.endpoint.secret_key().clone();
        let term_certificate = projected
            .term_certificate
            .as_ref()
            .ok_or_else(|| anyhow!("space {space_id} has no term certificate"))?;
        let device_certificate = projected
            .device_certificate
            .as_ref()
            .ok_or_else(|| anyhow!("space {space_id} has no device certificate"))?;
        let head = super::sign_owner_head(
            &keys.k_secret,
            &device,
            &space_key,
            term_certificate,
            device_certificate,
            term_certificate.body().term,
            epoch,
            latest.body().seq + 1,
            latest.body().root,
            Some(latest.hash()),
            now,
            Some(blob_hash),
            projected.denied_grants(),
            projected.denied_nodes(),
        )?;
        let mut events = sealed_events;
        events.push(V2Event::EnvelopeSetPublished {
            epoch,
            blob_hash: hex::encode(blob_hash),
        });
        events.push(V2Event::HeadSigned { head });
        service.emit(space_id, &events).await?;
        Ok(blob_hash)
    }

    /// Opens the envelope addressed to `holder` from a published envelope set.
    pub async fn open_envelope_from_set(
        state: &AppState,
        space_id: &str,
        envelope_set_hash: &[u8; 32],
        holder: &SecretKey,
    ) -> Result<Option<[u8; 32]>> {
        let Some(bytes) = super::read_blob(state, envelope_set_hash).await? else {
            return Ok(None);
        };
        let set: EnvelopeSet = postcard::from_bytes(&bytes).context("decode envelope set")?;
        let space_key: SpaceId = space_id.parse()?;
        let lookup = envelope_lookup(&space_key, &holder.public());
        let Some(envelope) = set
            .envelopes
            .iter()
            .find(|envelope| envelope.lookup == lookup)
        else {
            return Ok(None);
        };
        match open_epoch_key(&space_key, envelope, holder) {
            Ok(key) => Ok(Some(key)),
            Err(kinhive_protocol::KeyError::EnvelopeMismatch) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    /// Starts the scheduled-rotation task when an interval is configured.
    ///
    /// The mechanism ships disabled (`None`): no task is spawned.
    pub fn start_rotation_loop(state: Arc<AppState>) -> Option<tokio::task::JoinHandle<()>> {
        let interval = state.config.space_v2_rotation_interval_secs?;
        if interval == 0 {
            return None;
        }
        Some(tokio::spawn(async move {
            let mut jitter = crate::backoff::Jitter::for_task(crate::backoff::seed_from_key(
                "space-v2-rotation",
            ));
            let base = Duration::from_secs(interval);
            let tick = crate::backoff::jittered(
                base,
                Duration::from_secs(1),
                crate::backoff::JITTER_RATIO,
                jitter.sample(),
            );
            let mut ticker = tokio::time::interval(tick.max(Duration::from_secs(1)));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let now = crate::services::window_service::now_secs();
                let space_ids: Vec<String> = state
                    .space_v2
                    .spaces_snapshot()
                    .into_iter()
                    .filter(|(id, _)| state.space_v2.is_owner(id))
                    .map(|(id, _)| id)
                    .collect();
                for space_id in space_ids {
                    let last = state
                        .space_v2
                        .space(&space_id)
                        .map(|space| space.runtime.last_rotation_at)
                        .unwrap_or(0);
                    if scheduled_rotation_due(&state.config, last, now)
                        && let Err(error) =
                            Self::rotate_epoch(&state, &space_id, "scheduled", now).await
                    {
                        tracing::warn!(%error, space_id, "scheduled epoch rotation failed");
                    }
                }
            }
        }))
    }

    /// The v2 rotation events a grant removal produces, to append in the same
    /// batch as the grant's deny entry.
    ///
    /// One rotation per space whose removal batch takes away at least one
    /// Read-or-stronger grant; a Fetch-only removal updates the head's deny
    /// registers without rotating. Returns the domain events to append and the
    /// reducers to apply after the append succeeds.
    pub async fn revocation_events(
        state: &AppState,
        removal: &GrantRemoval,
    ) -> Result<(
        Vec<DomainEvent>,
        Vec<(String, Vec<V2Event>, Option<RotationApply>)>,
        Vec<TempTag>,
    )> {
        let now = crate::services::window_service::now_secs();
        struct PerSpace {
            rotate: bool,
            grant_keys: Vec<[u8; 16]>,
            node_hashes: Vec<[u8; 32]>,
        }
        let mut per_space: BTreeMap<String, PerSpace> = BTreeMap::new();
        for revoked in &removal.grants {
            if !state.space_v2.is_v2(&revoked.share_id) {
                continue;
            }
            let Some(grant) = state
                .ticket_store
                .projected_active_peer_grant_for_node_share(&revoked.node_id, &revoked.share_id)
                .await
                .context("load grant for v2 revocation")?
            else {
                continue;
            };
            let Ok(space_key) = revoked.share_id.parse::<SpaceId>() else {
                continue;
            };
            let Some(grant_key) = crate::store::window_store::grant_key(&grant.grant_id) else {
                continue;
            };
            let record = state
                .ticket_store
                .materialize_grant(&grant.grant_id)
                .await
                .context("materialize grant for v2 revocation")?;
            let capability = record
                .as_ref()
                .map(|record| record.state.capability.clone())
                .unwrap_or_else(|| match grant.capability {
                    crate::store::peer_grant_store::GrantCapability::Write => "Write".into(),
                    _ => "Read".into(),
                });
            let rotates = !matches!(capability.as_str(), "Fetch" | "fetch");
            let entry = per_space
                .entry(revoked.share_id.clone())
                .or_insert(PerSpace {
                    rotate: false,
                    grant_keys: Vec::new(),
                    node_hashes: Vec::new(),
                });
            entry.rotate |= rotates;
            if !entry.grant_keys.contains(&grant_key) {
                entry.grant_keys.push(grant_key);
            }
            if let Ok(node) = revoked.node_id.parse::<EndpointId>() {
                let hash = kinhive_protocol::deny_node_hash(&space_key, &node);
                if !entry.node_hashes.contains(&hash) {
                    entry.node_hashes.push(hash);
                }
            }
        }

        let mut events = Vec::new();
        let mut updates = Vec::new();
        let mut held_tags: Vec<TempTag> = Vec::new();
        for (space_id, entry) in per_space {
            let (v2_events, rotation, space_tags) = if entry.rotate {
                let (events, apply, tags) = Self::rotation_events(
                    state,
                    &space_id,
                    "read-revocation",
                    entry.grant_keys,
                    entry.node_hashes,
                    now,
                )
                .await?;
                (events, Some(apply), tags)
            } else {
                (
                    Self::deny_update_events(
                        state,
                        &space_id,
                        entry.grant_keys,
                        entry.node_hashes,
                        now,
                    )
                    .await?,
                    None,
                    Vec::new(),
                )
            };
            held_tags.extend(space_tags);
            for event in &v2_events {
                events.push(v2_event(&space_id, event.clone()));
            }
            if !v2_events.is_empty() {
                updates.push((space_id, v2_events, rotation));
            }
        }
        Ok((events, updates, held_tags))
    }

    /// Extends the newest head's deny registers with the given revoked grant
    /// ids and denied node ids (their per-Space keyed hashes), signing a new
    /// head without rotating the epoch.
    pub async fn publish_deny_registers(
        state: &AppState,
        space_id: &str,
        denied_grants: Vec<[u8; 16]>,
        denied_nodes: &[EndpointId],
    ) -> Result<()> {
        let _guard = state.space_v2.lock_sequencer(space_id).await;
        let space_key: SpaceId = space_id.parse()?;
        let node_hashes: Vec<[u8; 32]> = denied_nodes
            .iter()
            .map(|node| kinhive_protocol::deny_node_hash(&space_key, node))
            .collect();
        let now = crate::services::window_service::now_secs();
        let events =
            Self::deny_update_events(state, space_id, denied_grants, node_hashes, now).await?;
        state.space_v2.emit(space_id, &events).await?;
        Ok(())
    }

    /// Applies events that were appended by another batch to the cached state.
    pub fn apply_projected_events(&self, space_id: &str, events: &[V2Event]) {
        self.with_space(space_id, |slot| {
            for event in events {
                if let Ok((next, _)) =
                    crate::domain::space_v2_reducer::V2Reducer::apply(&slot.state, event)
                {
                    slot.state = next;
                }
            }
        });
    }

    /// The key epoch numbers a Space currently holds.
    pub fn held_epochs(&self, space_id: &str) -> BTreeSet<u64> {
        self.keys
            .load_space(space_id)
            .ok()
            .flatten()
            .map(|keys| keys.epoch_keys.keys().copied().collect())
            .unwrap_or_default()
    }
}
