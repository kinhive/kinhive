//! Owned v2 Spaces: engine flag, manifest log, key service, holder path and
//! the serving toggle.
//!
//! An owned v2 Space is born at creation and keeps its engine. Its state is an
//! owner-sequenced manifest log: signed heads, encrypted pages addressed by a
//! snapshot index blob, and key epochs released to Read holders. The event
//! stream `spacev2:{space_id}` is the source of truth for the Space's
//! projected state; secret bytes live only in the key store.
//!
//! Spec: specs/space-identity.md § "Space Engine"
//! Spec: specs/sync-reconciliation.md § "Manifest Log"
//! Spec: specs/authorization.md § "Key Service"

pub mod holder;
pub mod key_service;
pub mod key_store;
pub mod manifest;
pub mod materialize;
mod watcher;

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use anyhow::{Context, Result, anyhow, bail};
use iroh::SecretKey;
use iroh_blobs::Hash;
use iroh_blobs::api::TempTag;
use kinhive_protocol::{
    DeviceCertificate, HeadTracker, ManifestEntry, PageRef, SignedHead, SymKey, TermCertificate,
    VerifiedHead,
};

use crate::AppState;
use crate::domain::space_v2_reducer::{V2Event, V2Reducer, V2State};
use crate::store::event_emitter::{emit_strict, v2_event};
use crate::store::ticket_store::SqliteTicketStore;

pub use key_store::{KeyStore, SpaceKeys};
pub use manifest::{RotationApply, SequenceOutcome, SnapshotFile};

/// Prefix of the ticket string a v2 invite carries. It intentionally is not an
/// `iroh-docs` `DocTicket`: a v2 Space has no namespace.
pub const V2_TICKET_PREFIX: &str = "kinhive-v2:";

/// The ticket string of an owned v2 Space invite.
pub fn v2_ticket_string(space_id: &str) -> String {
    format!("{V2_TICKET_PREFIX}{space_id}")
}

/// Whether `ticket` is a v2 invite marker rather than a doc ticket.
pub fn is_v2_ticket(ticket: &str) -> bool {
    ticket.starts_with(V2_TICKET_PREFIX)
}

/// The fresh 32 bytes of symmetric key material from the node RNG.
pub fn random_key() -> SymKey {
    SecretKey::generate().to_bytes()
}

/// The fresh 16-byte ceremony nonce for a device certificate.
pub fn random_nonce() -> Vec<u8> {
    let mut nonce = Vec::with_capacity(16);
    nonce.extend_from_slice(&SecretKey::generate().to_bytes()[..8]);
    nonce.extend_from_slice(&SecretKey::generate().to_bytes()[..8]);
    nonce
}

/// One page set of one head: its page addresses and the content references its
/// storage sections name.
#[derive(Debug, Clone, Default)]
pub struct PageSet {
    pub pages: Vec<PageRef>,
    pub content_refs: Vec<[u8; 32]>,
    pub key_epoch: u64,
}

/// A head sample reported by the sync status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadSample {
    pub node_id: String,
    pub term: Option<u64>,
    pub seq: Option<u64>,
    pub ok: bool,
}

/// Whether the holder's freshness is guaranteed: with a single known source it
/// is not (R8 invariant R9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Freshness {
    #[default]
    Guaranteed,
    Unguaranteed,
}

/// A joined owned v2 Space's holder-side state.
#[derive(Debug, Clone)]
pub struct JoinV2 {
    pub owner_node: String,
    pub owner_addr: Option<iroh::EndpointAddr>,
    /// The grant whose window this holder claims (hex grant id); the current
    /// window is read from the ticket store.
    pub grant_id: String,
    pub root_path: Option<String>,
    pub peers: Vec<iroh::EndpointId>,
}

/// The in-memory runtime of one Space on this node.
#[derive(Debug, Clone, Default)]
pub struct SpaceRuntime {
    /// The current snapshot's entries, keyed by path.
    pub entries: BTreeMap<String, ManifestEntry>,
    /// Whether `entries` reflects the newest head (an empty snapshot differs
    /// from a runtime that has not loaded one yet).
    pub entries_loaded: bool,
    /// Retained page sets, keyed by head sequence number.
    pub page_sets: BTreeMap<u64, PageSet>,
    /// Held page hashes and their `(bucket, part)`.
    pub pages: BTreeMap<[u8; 32], (u16, u16)>,
    /// The holder's head acceptance state.
    pub tracker: HeadTracker,
    /// The holder's newest accepted signed head.
    pub held_head: Option<SignedHead>,
    /// The holder's newest accepted verified head.
    pub held_verified: Option<VerifiedHead>,
    /// Epoch keys a holder received through K1.
    pub epoch_keys: BTreeMap<u64, SymKey>,
    /// The last sync's head samples.
    pub samples: Vec<HeadSample>,
    /// The holder's freshness verdict.
    pub freshness: Freshness,
    /// Paths written to the destination and verified, with their plaintext
    /// hash.
    pub materialized: BTreeMap<String, [u8; 32]>,
    /// The `(term, seq)` of the head whose snapshot is fully materialised.
    pub materialized_seq: Option<(u64, u64)>,
    /// The digest of the selection file `materialized_seq` was planned with.
    pub materialized_selection: Option<iroh_blobs::Hash>,
    /// The held window carries Fetch only (no Read): this holder mirrors the
    /// ciphertext and materialises nothing.
    pub fetch_only: bool,
    /// Decrypted page plaintexts the holder cached by page hash.
    pub page_plaintexts: BTreeMap<[u8; 32], Vec<ManifestEntry>>,
    /// The holder side of a joined Space.
    pub join: Option<JoinV2>,
    /// When this Space last rotated its key epoch.
    pub last_rotation_at: u64,
}

impl JoinV2 {
    /// The owner node's endpoint id, when the join carried an address.
    pub fn owner_id(&self) -> Option<iroh::EndpointId> {
        self.owner_addr.as_ref().map(|addr| addr.id)
    }
}

/// One owned v2 Space: its event-projected state and its runtime.
#[derive(Debug, Clone, Default)]
pub struct SpaceV2 {
    pub state: V2State,
    pub runtime: SpaceRuntime,
}

/// The node's owned v2 Space service.
pub struct SpaceV2Service {
    pub(crate) store: Arc<SqliteTicketStore>,
    pub(crate) keys: KeyStore,
    creation_enabled: AtomicBool,
    spaces: RwLock<HashMap<String, SpaceV2>>,
    sequencer: SpaceLocks,
    mirror: SpaceLocks,
}

/// One async lock per Space, created on first use.
#[derive(Default)]
struct SpaceLocks(std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>);

impl SpaceLocks {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<tokio::sync::Mutex<()>>>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    async fn lock(&self, space_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let mutex = self.map().entry(space_id.to_owned()).or_default().clone();
        mutex.lock_owned().await
    }
}

impl std::fmt::Debug for SpaceV2Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpaceV2Service")
            .field("creation_enabled", &self.creation_enabled())
            .finish_non_exhaustive()
    }
}

fn lock_spaces(
    spaces: &RwLock<HashMap<String, SpaceV2>>,
) -> std::sync::RwLockWriteGuard<'_, HashMap<String, SpaceV2>> {
    spaces
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn read_spaces(
    spaces: &RwLock<HashMap<String, SpaceV2>>,
) -> std::sync::RwLockReadGuard<'_, HashMap<String, SpaceV2>> {
    spaces
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Rebuilds the runtime a folded Space state implies: the persisted join, the
/// accepted head and a tracker seeded with it.
fn runtime_from_state(state: &crate::domain::space_v2_reducer::V2State) -> SpaceRuntime {
    let mut runtime = SpaceRuntime::default();
    if let Some(join) = &state.join {
        runtime.join = Some(JoinV2 {
            owner_node: join.owner_addr.id.to_string(),
            owner_addr: Some(join.owner_addr.clone()),
            grant_id: join.grant_id.clone(),
            root_path: join.root_path.clone(),
            peers: Vec::new(),
        });
        runtime.freshness = Freshness::Unguaranteed;
    }
    if let Some(head) = &state.held_head
        && let Ok(verified) = kinhive_protocol::verify_head(head)
    {
        let mut tracker = HeadTracker::new();
        let _ = tracker.evaluate(&verified);
        runtime.tracker = tracker;
        runtime.held_head = Some(head.clone());
        runtime.held_verified = Some(verified);
    }
    runtime
}

/// Whether a node serves `Head` for a Space given its cached state.
fn serves_head_in(space: &SpaceV2, is_owner: bool) -> bool {
    (is_owner && space.state.latest_head().is_some())
        || (space.state.serving && space.runtime.held_head.is_some())
}

/// The newest signed head this node holds for a cached Space: the owner's
/// latest signed head, or the head a holder accepted.
fn newest_head_in(space: &SpaceV2) -> Option<&SignedHead> {
    space
        .state
        .latest_head()
        .or(space.runtime.held_head.as_ref())
}

/// Whether a cached Space references `hash`: a content reference of a held
/// page set, a page hash, or a snapshot index hash (a head root).
fn space_references_hash_in(space: &SpaceV2, hash: &[u8; 32]) -> bool {
    if space
        .state
        .heads
        .iter()
        .any(|head| head.body().root == *hash)
    {
        return true;
    }
    if let Some(head) = &space.runtime.held_head
        && head.body().root == *hash
    {
        return true;
    }
    if space.runtime.pages.contains_key(hash) {
        return true;
    }
    for set in space.runtime.page_sets.values() {
        if set.content_refs.contains(hash) || set.pages.iter().any(|page| page.hash == *hash) {
            return true;
        }
    }
    space.runtime.entries.values().any(|entry| {
        entry
            .live_refs()
            .iter()
            .any(|reference| reference.hash == *hash)
    })
}

impl SpaceV2Service {
    /// Builds the service and folds every `spacev2:{space_id}` stream.
    pub async fn load(
        store: Arc<SqliteTicketStore>,
        data_dir: &Path,
        creation_enabled: bool,
    ) -> Result<Arc<Self>> {
        let keys = KeyStore::new(data_dir);
        let service = Self {
            store: store.clone(),
            keys,
            creation_enabled: AtomicBool::new(creation_enabled),
            spaces: RwLock::new(HashMap::new()),
            sequencer: SpaceLocks::default(),
            mirror: SpaceLocks::default(),
        };
        let removed = store.removed_share_ids().await.unwrap_or_default();
        for stream_id in store.list_stream_ids("spacev2:").await? {
            let Some(space_id) = stream_id.strip_prefix("spacev2:") else {
                continue;
            };
            if removed.contains(space_id) {
                // A removed Space is terminal for its namespace id (SPACE-008).
                continue;
            }
            if let Some(state) = fold_space(&store, space_id).await? {
                let runtime = runtime_from_state(&state);
                let mut spaces = lock_spaces(&service.spaces);
                spaces.insert(space_id.to_owned(), SpaceV2 { state, runtime });
            }
        }
        service.refresh_issuing_flag();
        Ok(Arc::new(service))
    }

    fn refresh_issuing_flag(&self) {}

    /// Whether `shareCreate` may create an owned v2 Space on this node.
    pub fn creation_enabled(&self) -> bool {
        self.creation_enabled.load(Ordering::SeqCst)
    }

    /// Switches the node-level creation flag.
    pub fn set_creation_enabled(&self, enabled: bool) {
        self.creation_enabled.store(enabled, Ordering::SeqCst);
    }

    /// The key store this service owns.
    pub fn key_store(&self) -> &KeyStore {
        &self.keys
    }

    /// The Space key `K` when this node holds it.
    pub fn k_secret(&self, space_id: &str) -> Result<Option<SecretKey>> {
        Ok(self.keys.load_space(space_id)?.map(|keys| keys.k_secret))
    }

    /// Whether this node holds `K` for any known, non-removed v2 Space.
    pub fn owns_any_space(&self) -> bool {
        let spaces = read_spaces(&self.spaces);
        spaces.keys().any(|id| self.keys.has_space_key(id))
    }

    /// Whether this node owns `space_id`: it holds `K` and the Space is in the
    /// service (a removed Space stays out even while its key file lingers).
    pub fn is_owner(&self, space_id: &str) -> bool {
        self.keys.has_space_key(space_id) && self.knows(space_id)
    }

    /// Whether `space_id` is a v2 Space this node knows about in its cache.
    pub fn is_v2(&self, space_id: &str) -> bool {
        read_spaces(&self.spaces)
            .get(space_id)
            .is_some_and(|space| space.state.is_v2())
    }

    /// Whether this node already holds state for `space_id` (owned or joined).
    pub fn knows(&self, space_id: &str) -> bool {
        read_spaces(&self.spaces).contains_key(space_id)
    }

    /// Drops `space_id` from the service (removed or purged): the cache entry
    /// and the Space's locks go, and the old state is returned so the caller
    /// can stage its hashes for reclaim. The stream and key file are left to
    /// the caller.
    pub fn forget(&self, space_id: &str) -> Option<SpaceV2> {
        let removed = lock_spaces(&self.spaces).remove(space_id);
        self.sequencer.map().remove(space_id);
        self.mirror.map().remove(space_id);
        removed
    }

    /// Serializes head-signing work per Space: one guard from reading the
    /// newest head through the append and the runtime cache update.
    pub(crate) async fn lock_sequencer(&self, space_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.sequencer.lock(space_id).await
    }

    /// Serializes changes to a joined Space's mirror root and its rows: held
    /// for one file's write by a sync pass, and while a path is freed.
    pub(crate) async fn lock_mirror(&self, space_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.mirror.lock(space_id).await
    }

    /// Folds `spacev2:{space_id}` fresh from the store.
    pub async fn space_state(&self, space_id: &str) -> Result<Option<V2State>> {
        if let Some(space) = self.space(space_id)
            && space.state.is_v2()
        {
            return Ok(Some(space.state));
        }
        let folded = fold_space(&self.store, space_id).await?;
        if let Some(state) = &folded {
            let mut spaces = lock_spaces(&self.spaces);
            let entry = spaces.entry(space_id.to_owned()).or_default();
            entry.state = state.clone();
        }
        Ok(folded)
    }

    /// Whether the cached snapshot names at least one present file.
    pub(crate) fn has_live_entries(&self, space_id: &str) -> bool {
        read_spaces(&self.spaces)
            .get(space_id)
            .is_some_and(|space| {
                space
                    .runtime
                    .entries
                    .values()
                    .any(|entry| !entry.is_tombstone())
            })
    }

    /// A clone of the cached Space, when loaded.
    pub fn space(&self, space_id: &str) -> Option<SpaceV2> {
        read_spaces(&self.spaces).get(space_id).cloned()
    }

    /// Every Space this service knows.
    pub fn spaces_snapshot(&self) -> Vec<(String, SpaceV2)> {
        read_spaces(&self.spaces)
            .iter()
            .map(|(id, space)| (id.clone(), space.clone()))
            .collect()
    }

    /// Runs `f` over the cached Space, inserting a default when absent.
    pub(crate) fn with_space<R>(&self, space_id: &str, f: impl FnOnce(&mut SpaceV2) -> R) -> R {
        let mut spaces = lock_spaces(&self.spaces);
        let space = spaces.entry(space_id.to_owned()).or_default();
        f(space)
    }

    /// Emits a batch of v2 Space events strictly and refreshes the cache.
    pub(crate) async fn emit(&self, space_id: &str, events: &[V2Event]) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        for event in events {
            if let V2Event::HeadSigned { head } = event {
                let cached_prev = read_spaces(&self.spaces)
                    .get(space_id)
                    .and_then(|space| space.state.latest_head())
                    .map(|head| head.hash());
                if head.body().prev != cached_prev {
                    bail!("v2 head does not extend the cached newest head");
                }
            }
        }
        let domain: Vec<_> = events
            .iter()
            .map(|event| v2_event(space_id, event.clone()))
            .collect();
        emit_strict(&self.store, &domain)
            .await
            .context("persist v2 space events")?;
        let mut spaces = lock_spaces(&self.spaces);
        let entry = spaces.entry(space_id.to_owned()).or_default();
        for event in events {
            let (next, _) = V2Reducer::apply(&entry.state, event)
                .map_err(|err| anyhow!("apply v2 event: {}", err.message))?;
            entry.state = next;
        }
        Ok(())
    }

    /// Creates an owned v2 Space: `K`, the Space secret, epoch 0, the owner
    /// device and term certificates, and the genesis head over an empty
    /// snapshot. No `iroh-docs` namespace exists for it.
    pub async fn create_space(
        state: &Arc<AppState>,
        name: &str,
        root_path: Option<String>,
    ) -> Result<CreatedV2Space> {
        let k_secret = SecretKey::generate();
        let space = kinhive_protocol::SpaceId::from_bytes(*k_secret.public().as_bytes());
        let space_id = space.to_string();
        let space_secret = random_key();
        let epoch_key = random_key();
        let device = state.endpoint.secret_key().clone();
        let device_certificate = DeviceCertificate::issue(&k_secret, &device, random_nonce())?;
        let term_certificate = TermCertificate::issue(&k_secret, device.public(), 1)?;
        state
            .space_v2
            .keys
            .create_space(&space_id, k_secret.clone(), space_secret, epoch_key)?;

        let created_at = chrono::Utc::now().to_rfc3339();
        let now = crate::services::window_service::now_secs();

        // The genesis snapshot: an empty page set, its index blob and head.
        let index = kinhive_protocol::SnapshotIndex::build(0, Vec::new())?;
        let index_bytes = kinhive_protocol::encode_snapshot_index(&index)?;
        let (root, _genesis_index_tag) = store_blob(state, &space_id, index_bytes).await?;
        let head = sign_owner_head(
            &k_secret,
            &device,
            &space,
            &term_certificate,
            &device_certificate,
            1,
            0,
            0,
            root,
            None,
            now,
            None,
            Vec::new(),
            Vec::new(),
        )?;

        let events = vec![
            V2Event::EngineChosen {
                name: name.to_owned(),
                root_path: root_path.clone(),
                owner_node: state.our_node_id.clone(),
                created_at: created_at.clone(),
            },
            V2Event::DeviceCertified {
                certificate: device_certificate,
            },
            V2Event::TermCertified {
                certificate: term_certificate,
            },
            V2Event::KeyEpochCreated {
                epoch: 0,
                cause: "creation".to_owned(),
            },
            V2Event::ServingToggled { serving: true },
            V2Event::HeadSigned { head },
        ];
        state.space_v2.emit(&space_id, &events).await?;

        state.space_v2.with_space(&space_id, |slot| {
            slot.runtime.entries_loaded = true;
            slot.runtime.page_sets.insert(
                0,
                PageSet {
                    pages: Vec::new(),
                    content_refs: Vec::new(),
                    key_epoch: 0,
                },
            );
            slot.runtime.last_rotation_at = now;
        });

        // This node holds a Space's signing material, so the control plane
        // serves `WindowRenew`.
        state.space_issuing.store(true, Ordering::SeqCst);

        Ok(CreatedV2Space {
            space_id: space,
            name: name.to_owned(),
            created_at,
            root_path,
        })
    }

    /// Switches the serving toggle for `space_id`.
    pub async fn set_serving(&self, space_id: &str, serving: bool) -> Result<()> {
        self.emit(space_id, &[V2Event::ServingToggled { serving }])
            .await?;
        self.with_space(space_id, |slot| {
            slot.state.serving = serving;
        });
        Ok(())
    }

    /// The serving toggle of `space_id`.
    pub fn serving(&self, space_id: &str) -> bool {
        self.space(space_id)
            .map(|space| space.state.serving)
            .unwrap_or(false)
    }

    /// The newest signed head this node holds for `space_id`.
    pub fn newest_head(&self, space_id: &str) -> Option<SignedHead> {
        self.space(space_id).and_then(|space| {
            space
                .state
                .latest_head()
                .cloned()
                .or_else(|| space.runtime.held_head.clone())
        })
    }

    /// Whether this node serves `Head` for `space_id`: the owner's node, or
    /// any node with serving activated that holds a verified head.
    pub fn serves_head_for(&self, space_id: &str) -> bool {
        let spaces = read_spaces(&self.spaces);
        spaces
            .get(space_id)
            .is_some_and(|space| serves_head_in(space, self.keys.has_space_key(space_id)))
    }

    /// Whether this node holds a verified head for any joined Space.
    pub fn holds_any_head(&self) -> bool {
        read_spaces(&self.spaces)
            .values()
            .any(|space| space.runtime.held_head.is_some())
    }

    /// Whether this node serves `Head` for any Space.
    pub fn serves_head(&self) -> bool {
        let spaces = read_spaces(&self.spaces);
        spaces
            .iter()
            .any(|(space_id, space)| serves_head_in(space, self.keys.has_space_key(space_id)))
    }

    /// Whether `space_id` references `hash`: a content reference of a held
    /// page set, a page hash, or a snapshot index hash (a head root).
    pub fn space_references_hash(&self, space_id: &str, hash: &[u8; 32]) -> bool {
        let spaces = read_spaces(&self.spaces);
        spaces
            .get(space_id)
            .is_some_and(|space| space_references_hash_in(space, hash))
    }

    /// The owned v2 byte-plane decision (R6): serve `hash` to
    /// `requester_node` when this node's serving toggle is on for a Space
    /// referencing it, unless the requester is on that Space's byte-plane deny
    /// register in the newest head this node holds.
    pub fn serves_hash_to(&self, space_id: &str, requester_node: &str, hash: &Hash) -> bool {
        let spaces = read_spaces(&self.spaces);
        let Some(space) = spaces.get(space_id) else {
            return false;
        };
        if !space.state.serving {
            return false;
        }
        let hash: [u8; 32] = *hash.as_bytes();
        if !space_references_hash_in(space, &hash) {
            return false;
        }
        let Ok(requester) = requester_node.parse::<iroh::EndpointId>() else {
            return false;
        };
        let Ok(space_key) = space_id.parse::<kinhive_protocol::SpaceId>() else {
            return false;
        };
        let deny_hash = kinhive_protocol::deny_node_hash(&space_key, &requester);
        match newest_head_in(space) {
            Some(head) => !head.body().denied_nodes.as_slice().contains(&deny_hash),
            None => true,
        }
    }

    /// Whether any held head's deny register denies `entry`.
    ///
    /// Used by a non-owner node verifying a window against the newest head it
    /// holds: a grant id listed in a head's `denied_grants`, or a node whose
    /// per-Space keyed hash is listed in `denied_nodes`.
    pub fn any_head_denies(&self, entry: kinhive_protocol::DenyKey) -> bool {
        use kinhive_protocol::DenyKey;
        let spaces = read_spaces(&self.spaces);
        for (space_id, space) in spaces.iter() {
            let Some(head) = space
                .runtime
                .held_head
                .as_ref()
                .or(space.state.latest_head())
            else {
                continue;
            };
            let body = head.body();
            match entry {
                DenyKey::Grant(grant_id) => {
                    if body.denied_grants.as_slice().contains(&grant_id) {
                        return true;
                    }
                }
                DenyKey::Device(node) => {
                    let Ok(space_key) = space_id.parse::<kinhive_protocol::SpaceId>() else {
                        continue;
                    };
                    let hash = kinhive_protocol::deny_node_hash(&space_key, &node);
                    if body.denied_nodes.as_slice().contains(&hash) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
}

/// What creating an owned v2 Space returned.
#[derive(Debug, Clone)]
pub struct CreatedV2Space {
    pub space_id: kinhive_protocol::SpaceId,
    pub name: String,
    pub created_at: String,
    pub root_path: Option<String>,
}

/// Folds one `spacev2:{space_id}` stream into its state.
pub async fn fold_space(store: &SqliteTicketStore, space_id: &str) -> Result<Option<V2State>> {
    let stream_id = format!("spacev2:{space_id}");
    let stored = store.load_stream(&stream_id, None).await?;
    if stored.is_empty() {
        return Ok(None);
    }
    let mut state = V2State::empty();
    for record in &stored {
        let event: V2Event = serde_json::from_str(&record.payload)
            .with_context(|| format!("decode {} on {stream_id}", record.event_type))?;
        let (next, _) = V2Reducer::apply(&state, &event)
            .map_err(|err| anyhow!("apply v2 event: {}", err.message))?;
        state = next;
    }
    Ok(Some(state))
}

/// Stores `bytes` as a blob and registers its hash under `space_id`.
///
/// Returns the hash with the store's temporary tag; the caller holds the tag
/// until the head that references the blob is emitted and its page set cached,
/// so a reclaim sweep cannot collect the blob in between.
pub(crate) async fn store_blob(
    state: &AppState,
    space_id: &str,
    bytes: Vec<u8>,
) -> Result<([u8; 32], TempTag)> {
    let hash = *blake3::hash(&bytes).as_bytes();
    let expected = Hash::from(hash);
    let tag = state
        .blobs
        .blobs()
        .add_bytes(bytes::Bytes::from(bytes))
        .temp_tag()
        .await
        .context("store blob")?;
    if *tag.as_ref() != expected {
        bail!("stored blob hash differs from its content hash");
    }
    state.blob_share_index.register(expected, space_id).await;
    Ok((hash, tag))
}

/// Reads a blob from the local store.
pub(crate) async fn read_blob(state: &AppState, hash: &[u8; 32]) -> Result<Option<Vec<u8>>> {
    let raw = Hash::from(*hash);
    if !state.blobs.blobs().has(raw).await.context("probe blob")? {
        return Ok(None);
    }
    let bytes = state
        .blobs
        .blobs()
        .get_bytes(raw)
        .await
        .map_err(|err| anyhow!("read blob: {err}"))?;
    Ok(Some(bytes.to_vec()))
}

/// Signs an owner head with the node's device key.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sign_owner_head(
    _k_secret: &SecretKey,
    device: &SecretKey,
    space: &kinhive_protocol::SpaceId,
    term_certificate: &TermCertificate,
    device_certificate: &DeviceCertificate,
    term: u64,
    key_epoch: u64,
    seq: u64,
    root: [u8; 32],
    prev: Option<[u8; 32]>,
    timestamp: u64,
    envelopes: Option<[u8; 32]>,
    denied_grants: Vec<[u8; 16]>,
    denied_nodes: Vec<[u8; 32]>,
) -> Result<SignedHead> {
    let body = kinhive_protocol::HeadBody {
        version: kinhive_protocol::HEAD_VERSION,
        space: *space,
        term,
        key_epoch,
        seq,
        root,
        prev,
        timestamp,
        envelopes,
        denied_grants: kinhive_protocol::BoundedVec::new(denied_grants)?,
        denied_nodes: kinhive_protocol::BoundedVec::new(denied_nodes)?,
    };
    let head = kinhive_protocol::sign_head(
        body,
        term_certificate.clone(),
        device_certificate.clone(),
        device,
    )?;
    Ok(head)
}
