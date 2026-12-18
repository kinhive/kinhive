//! Blob-level authorization via iroh-blobs EventSender interception.
//!
//! When a peer requests a blob, we verify that the peer has an active grant
//! for at least one share that references the requested hash.
//!
//! ## Architecture
//!
//! We create an [`EventSender`] with [`RequestMode::Intercept`] for get
//! requests. The provider fires a `GetRequestReceived` event before serving
//! each blob, and we respond with `Ok(())` (allow) or
//! `Err(AbortReason::Permission)` (reject).
//!
//! A [`BlobShareIndex`] maps blob hashes → set of share IDs that reference
//! them. It is populated at startup from the persisted doc manifests and kept
//! up to date during sync and on every doc entry publication.
//!
//! ## Fail-closed policy
//!
//! Authorization is deny-by-default: a hash no share references is rejected
//! unless it sits on the explicit [`InternalBlobAllowList`], and a store error
//! during grant lookup denies instead of allowing. Share metadata blobs
//! (`meta:name`, `meta:file:*`, …) are share-scoped like file content and
//! require the same grant — nothing is implicitly internal.
//!
//! Requests are authorized in their whole-blob shape only: a request whose
//! ranges address the child of a `HashSeq` is refused, because iroh-blobs serves
//! that child without a second authorization check.
//!
//! ## Tier 2 Optimizations
//!
//! - Share IDs stored as fixed 32-byte arrays instead of heap-allocated Strings.
//! - `SmallVec<[ShareId; 1]>` for the common single-share case (no heap alloc).
//! - 16-shard RwLock to reduce write contention during batch registration.

use std::collections::{HashMap, HashSet};
use std::hash::DefaultHasher;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use iroh::EndpointId;
use iroh_blobs::Hash;
use iroh_blobs::protocol::{ChunkRangesSeq, GetManyRequest};
use iroh_blobs::provider::events::{
    AbortReason, ConnectMode, EventMask, EventSender, ObserveMode, ProviderMessage, RequestMode,
};
use smallvec::SmallVec;
use tokio::sync::RwLock;
use tracing::{debug, warn};

use crate::ticket_store::SqliteTicketStore;

// ── Compact Share ID ─────────────────────────────────────────────────────────

/// Fixed 32-byte share identifier — avoids heap allocation of String (52+ bytes).
///
/// Share IDs in this codebase are hex-encoded iroh namespace IDs. We store the
/// raw bytes to save ~20 bytes per entry. Conversion is done at the boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShareId([u8; 32]);

impl ShareId {
    /// Create a ShareId from a string share identifier.
    /// Decodes hex if the string is a 64-char hex-encoded ID, otherwise
    /// falls back to a stable hash of the string.
    pub fn from_share_id(s: &str) -> Self {
        // Try to decode as hex (64 hex chars = 32 bytes)
        if s.len() == 64
            && let Ok(bytes) = Self::decode_hex(s)
        {
            return Self(bytes);
        }
        // Fallback: hash the string to get a stable 32-byte ID
        use std::hash::{Hash as StdHash, Hasher};
        let mut hasher = DefaultHasher::new();
        s.hash(&mut hasher);
        let h = hasher.finish();
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&h.to_le_bytes());
        // Include more of the string to avoid collisions
        let s_bytes = s.as_bytes();
        let copy_len = s_bytes.len().min(24);
        bytes[8..8 + copy_len].copy_from_slice(&s_bytes[..copy_len]);
        Self(bytes)
    }

    /// The hex form of this share id (the Space id for a 64-hex Space).
    pub fn to_hex_string(&self) -> String {
        data_encoding::HEXLOWER.encode(&self.0)
    }

    fn decode_hex(s: &str) -> Result<[u8; 32], ()> {
        let mut bytes = [0u8; 32];
        let s = s.as_bytes();
        for i in 0..32 {
            let hi = Self::hex_nibble(s[i * 2]).ok_or(())?;
            let lo = Self::hex_nibble(s[i * 2 + 1]).ok_or(())?;
            bytes[i] = (hi << 4) | lo;
        }
        Ok(bytes)
    }

    fn hex_nibble(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
}

// ── Sharded BlobShareIndex ───────────────────────────────────────────────────

const SHARD_COUNT: usize = 16;

type ShardMap = HashMap<Hash, SmallVec<[ShareId; 1]>>;

/// Maps blob hashes to the set of share IDs that reference them.
///
/// Uses 16 shards (partitioned by first byte of hash) to reduce RwLock
/// contention. Share IDs use a compact 32-byte representation instead of
/// heap-allocated Strings.
#[derive(Debug, Clone)]
pub struct BlobShareIndex {
    shards: Arc<[RwLock<ShardMap>; SHARD_COUNT]>,
    share_lookups: Arc<AtomicU64>,
}

impl Default for BlobShareIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl BlobShareIndex {
    pub fn new() -> Self {
        Self {
            shards: Arc::new(std::array::from_fn(|_| RwLock::new(HashMap::new()))),
            share_lookups: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn share_lookups(&self) -> u64 {
        self.share_lookups.load(Ordering::Relaxed)
    }

    fn shard_index(hash: &Hash) -> usize {
        hash.as_bytes()[0] as usize % SHARD_COUNT
    }

    /// Register that `hash` appears in `share_id`.
    pub async fn register(&self, hash: Hash, share_id: &str) {
        let sid = ShareId::from_share_id(share_id);
        let idx = Self::shard_index(&hash);
        let mut shard = self.shards[idx].write().await;
        let entry = shard.entry(hash).or_default();
        if !entry.contains(&sid) {
            entry.push(sid);
        }
    }

    /// Register multiple hashes for a share.
    pub async fn register_batch(&self, hashes: &[Hash], share_id: &str) {
        let sid = ShareId::from_share_id(share_id);

        // Group hashes by shard to minimize lock acquisitions.
        let mut by_shard: [Vec<Hash>; SHARD_COUNT] = std::array::from_fn(|_| Vec::new());
        for hash in hashes {
            by_shard[Self::shard_index(hash)].push(*hash);
        }

        for (i, shard_hashes) in by_shard.iter().enumerate() {
            if shard_hashes.is_empty() {
                continue;
            }
            let mut shard = self.shards[i].write().await;
            for hash in shard_hashes {
                let entry = shard.entry(*hash).or_default();
                if !entry.contains(&sid) {
                    entry.push(sid);
                }
            }
        }
    }

    /// Atomically replace all hashes for a share. Removes stale entries from
    /// deleted files and adds new ones. This is the primary mechanism for
    /// stale hash eviction (Tier 1).
    pub async fn replace_share(&self, share_id: &str, hashes: &[Hash]) {
        let sid = ShareId::from_share_id(share_id);

        // Group new hashes by shard.
        let mut new_by_shard: [Vec<Hash>; SHARD_COUNT] = std::array::from_fn(|_| Vec::new());
        for hash in hashes {
            new_by_shard[Self::shard_index(hash)].push(*hash);
        }

        // Process each shard: remove stale entries, add new ones.
        for (i, new_hashes) in new_by_shard.iter().enumerate() {
            let mut shard = self.shards[i].write().await;

            // Build a set of new hashes for O(1) lookup.
            let new_set: std::collections::HashSet<&Hash> = new_hashes.iter().collect();

            // Remove this share from hashes no longer in the manifest.
            shard.retain(|hash, shares| {
                if new_set.contains(hash) {
                    return true; // Will be handled in the add pass.
                }
                shares.retain(|s| s != &sid);
                !shares.is_empty()
            });

            // Add the share to all new hashes.
            for hash in new_hashes {
                let entry = shard.entry(*hash).or_default();
                if !entry.contains(&sid) {
                    entry.push(sid);
                }
            }
        }
    }

    /// Get the set of share IDs (as hex strings) that reference a given hash.
    pub async fn shares_for_hash(&self, hash: &Hash) -> Vec<ShareId> {
        self.share_lookups.fetch_add(1, Ordering::Relaxed);
        let idx = Self::shard_index(hash);
        let shard = self.shards[idx].read().await;
        shard.get(hash).cloned().unwrap_or_default().into_vec()
    }

    /// Check if `hash` is referenced by any share in `granted_shares`.
    async fn hash_authorized_for_shares(
        &self,
        hash: &Hash,
        granted_shares: &HashSet<ShareId>,
    ) -> bool {
        self.share_lookups.fetch_add(1, Ordering::Relaxed);
        let idx = Self::shard_index(hash);
        let shard = self.shards[idx].read().await;
        shard.get(hash).is_some_and(|shares| {
            shares
                .iter()
                .any(|share_id| granted_shares.contains(share_id))
        })
    }

    /// Check if any share references this hash. More efficient than
    /// `shares_for_hash` when you only need a boolean answer.
    pub async fn is_tracked(&self, hash: &Hash) -> bool {
        let idx = Self::shard_index(hash);
        let shard = self.shards[idx].read().await;
        shard.contains_key(hash)
    }

    /// Remove all entries associated with a share (called on share removal).
    pub async fn deregister_share(&self, share_id: &str) {
        let sid = ShareId::from_share_id(share_id);
        for shard_lock in self.shards.iter() {
            let mut shard = shard_lock.write().await;
            shard.retain(|_hash, shares| {
                shares.retain(|s| s != &sid);
                !shares.is_empty()
            });
        }
    }

    /// Total number of unique hashes tracked across all shards.
    pub async fn hash_count(&self) -> usize {
        let mut total = 0;
        for shard_lock in self.shards.iter() {
            total += shard_lock.read().await.len();
        }
        total
    }
}

// ── Connection tracking ──────────────────────────────────────────────────────

/// Maps connection IDs to the peer's endpoint ID (NodeId).
#[derive(Debug, Default)]
struct ConnectionMap {
    inner: HashMap<u64, EndpointId>,
}

// ── Fail-closed authorization policy ─────────────────────────────────────────

/// Explicit allow-list of blob hashes that bypass share-grant checks.
///
/// Blob authorization is deny-by-default: a hash that no share references is
/// rejected. Share metadata blobs (`meta:name`, `meta:file:*`, …) are not
/// internal — they are registered per share in [`BlobShareIndex`] and require
/// the same grant as file content. This list is for hashes that every
/// connected peer must be able to fetch; it is empty in production.
#[derive(Debug, Clone, Default)]
pub struct InternalBlobAllowList {
    hashes: Arc<std::sync::RwLock<std::collections::HashSet<Hash>>>,
}

impl InternalBlobAllowList {
    pub fn new() -> Self {
        Self::default()
    }

    /// Allow `hash` to any connected peer without a share grant.
    pub fn allow(&self, hash: Hash) {
        self.hashes
            .write()
            .unwrap_or_else(|err| err.into_inner())
            .insert(hash);
    }

    pub fn contains(&self, hash: &Hash) -> bool {
        self.hashes
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .contains(hash)
    }
}

/// Outcome of a blob authorization check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobAccessDecision {
    /// The hash is on the internal allow-list, or the peer holds a grant for
    /// at least one share referencing it.
    Allow,
    /// No share references the hash and it is not on the internal allow-list.
    DenyUnknownHash,
    /// Shares reference the hash but the peer holds no grant for any of them.
    DenyNoGrant,
    /// Grant lookup failed — authorization data is unavailable.
    DenyStoreError,
}

impl BlobAccessDecision {
    pub fn is_allowed(self) -> bool {
        matches!(self, Self::Allow)
    }

    fn reason(self) -> &'static str {
        match self {
            Self::Allow => "allowed",
            Self::DenyUnknownHash => "hash not referenced by any share",
            Self::DenyNoGrant => "peer has no grant for a share referencing this hash",
            Self::DenyStoreError => "grant lookup failed",
        }
    }
}

/// Decide whether `node_id` may fetch `hash`, deny-by-default.
///
/// Allowed when the hash is on the internal allow-list, or when the peer holds
/// a projected grant for at least one share referencing the hash. Untracked
/// hashes and store errors deny.
///
/// Every lookup a refusal needs runs before the decision is taken, so the cost
/// of a denial does not say whether the hash is tracked: both deny paths read
/// the share index and project the peer's grants exactly once. The variant and
/// the logged reason stay server-side diagnostic detail — the wire carries the
/// same permission abort either way.
pub async fn authorize_blob_access(
    ticket_store: &SqliteTicketStore,
    node_id: &str,
    hash: &Hash,
    index: &BlobShareIndex,
    internal: &InternalBlobAllowList,
) -> BlobAccessDecision {
    if internal.contains(hash) {
        return BlobAccessDecision::Allow;
    }
    let shares = index.shares_for_hash(hash).await;
    let peer_grants = match ticket_store.projected_peer_grants_for_node(node_id).await {
        Ok(grants) => grants,
        Err(e) => {
            warn!(error = %e, node_id, "failed to query peer grants for blob auth");
            return BlobAccessDecision::DenyStoreError;
        }
    };

    if shares.is_empty() {
        return BlobAccessDecision::DenyUnknownHash;
    }
    let granted = shares.iter().any(|share_id| {
        peer_grants
            .iter()
            .any(|grant| ShareId::from_share_id(&grant.share_id) == *share_id)
    });
    if granted {
        return BlobAccessDecision::Allow;
    }

    BlobAccessDecision::DenyNoGrant
}

/// Decide whether `node_id` may fetch `hash`, applying the owned v2 Space rule
/// to hashes referenced only by owned v2 Spaces.
///
/// The v2 rule is the R6 rule: serve when this node's serving toggle is on for
/// a Space referencing the hash, unless the requester is on that Space's
/// byte-plane deny register in the newest head the node holds; no projected
/// peer grant is checked. A hash any v1 share references keeps the
/// projected-grant gate.
pub async fn authorize_blob_access_v2(
    ticket_store: &SqliteTicketStore,
    node_id: &str,
    hash: &Hash,
    index: &BlobShareIndex,
    internal: &InternalBlobAllowList,
    v2: Option<&crate::services::space_v2::SpaceV2Service>,
) -> BlobAccessDecision {
    if internal.contains(hash) {
        return BlobAccessDecision::Allow;
    }
    let shares = index.shares_for_hash(hash).await;
    if shares.is_empty() {
        return BlobAccessDecision::DenyUnknownHash;
    }
    let mut v2_spaces: Vec<String> = Vec::new();
    let mut v1_shares: Vec<ShareId> = Vec::new();
    match v2 {
        Some(v2) => {
            for share in &shares {
                let id = share.to_hex_string();
                if v2.is_v2(&id).await {
                    v2_spaces.push(id);
                } else {
                    v1_shares.push(*share);
                }
            }
        }
        None => v1_shares = shares.clone(),
    }
    if !v1_shares.is_empty() {
        let peer_grants = match ticket_store.projected_peer_grants_for_node(node_id).await {
            Ok(grants) => grants,
            Err(e) => {
                warn!(error = %e, node_id, "failed to query peer grants for blob auth");
                return BlobAccessDecision::DenyStoreError;
            }
        };
        let granted = v1_shares.iter().any(|share_id| {
            peer_grants
                .iter()
                .any(|grant| ShareId::from_share_id(&grant.share_id) == *share_id)
        });
        if granted {
            return BlobAccessDecision::Allow;
        }
        return BlobAccessDecision::DenyNoGrant;
    }
    if let Some(v2) = v2 {
        for space_id in &v2_spaces {
            if v2.serves_hash_to(space_id, node_id, hash) {
                return BlobAccessDecision::Allow;
            }
        }
    }
    BlobAccessDecision::DenyNoGrant
}

/// Batch form of [`authorize_blob_access_v2`]: allowed only when every hash is.
pub async fn authorize_blob_batch_v2(
    ticket_store: &SqliteTicketStore,
    node_id: &str,
    hashes: &[Hash],
    index: &BlobShareIndex,
    internal: &InternalBlobAllowList,
    v2: Option<&crate::services::space_v2::SpaceV2Service>,
) -> bool {
    if hashes.is_empty() {
        return true;
    }
    let mut allowed = true;
    for hash in hashes {
        allowed &= authorize_blob_access_v2(ticket_store, node_id, hash, index, internal, v2)
            .await
            .is_allowed();
    }
    allowed
}

/// Decide a whole `get_many` batch: allowed only when every hash is.
///
/// Every hash is examined before the batch is answered — the loop has no early
/// exit — so the request costs the same whichever hash refused it and the peer
/// cannot learn from the shape of the work which entry failed.
pub async fn authorize_blob_batch(
    ticket_store: &SqliteTicketStore,
    node_id: &str,
    hashes: &[Hash],
    index: &BlobShareIndex,
    internal: &InternalBlobAllowList,
) -> bool {
    if hashes.is_empty() {
        return true;
    }

    let mut has_non_internal = false;
    for hash in hashes {
        has_non_internal |= !internal.contains(hash);
    }
    if !has_non_internal {
        return true;
    }

    let peer_grants = match ticket_store.projected_peer_grants_for_node(node_id).await {
        Ok(grants) => grants,
        Err(e) => {
            warn!(error = %e, node_id, "failed to query peer grants for blob auth");
            return false;
        }
    };

    let granted_shares: HashSet<ShareId> = peer_grants
        .iter()
        .map(|grant| ShareId::from_share_id(&grant.share_id))
        .collect();

    let mut allowed = true;
    for hash in hashes {
        if internal.contains(hash) {
            continue;
        }
        allowed &= index
            .hash_authorized_for_shares(hash, &granted_shares)
            .await;
    }
    allowed
}

// ── Request shape ────────────────────────────────────────────────────────────

/// Blob authorization covers whole raw blobs only.
///
/// iroh-blobs serves the range at offset 0 as the requested blob and every range
/// at offset >= 1 as the child of a `HashSeq` root, which it reads and sends
/// without a second authorization check. A `get` therefore has to select exactly
/// one blob at offset 0; a selection that addresses children is refused instead
/// of partially served.
fn get_selects_root_blob(ranges: &ChunkRangesSeq) -> bool {
    ranges.is_blob()
}

/// A `get_many` batch requests one root blob per hash, the range at offset `i`
/// selecting the content of `hashes[i]` — this path never dereferences a
/// collection. Selections outside the batch are refused so a mixed batch cannot
/// widen the set of blobs its hash checks authorize.
fn get_many_selects_batch(request: &GetManyRequest) -> bool {
    !request.ranges.is_infinite()
        && request
            .ranges
            .iter()
            .enumerate()
            .all(|(offset, ranges)| ranges.is_empty() || offset < request.hashes.len())
}

/// The shadow's inputs: the ring and the deny projection it reads.
#[derive(Clone)]
pub struct ShadowInputs {
    pub shadow: crate::space_shadow::SpaceShadow,
    pub deny: Arc<crate::store::deny_snapshot::DenySnapshot>,
}

impl ShadowInputs {
    /// Records one gate decision against the target rule.
    pub async fn record(
        &self,
        node_id: &str,
        hash: &Hash,
        index: &BlobShareIndex,
        decision: BlobAccessDecision,
    ) {
        self.record_with_shares(node_id, decision, &index.shares_for_hash(hash).await)
            .await;
    }

    /// Records a whole `get_many` batch, one comparison per hash.
    ///
    /// The batch answers one decision; a refusal is reported per hash as the
    /// class that hash's own missing grant or unknown-hash state implies.
    pub async fn record_batch(
        &self,
        node_id: &str,
        hashes: &[Hash],
        index: &BlobShareIndex,
        allowed: bool,
    ) {
        for hash in hashes {
            let shares = index.shares_for_hash(hash).await;
            let decision = if allowed {
                BlobAccessDecision::Allow
            } else if shares.is_empty() {
                BlobAccessDecision::DenyUnknownHash
            } else {
                BlobAccessDecision::DenyNoGrant
            };
            self.record_with_shares(node_id, decision, &shares).await;
        }
    }

    async fn record_with_shares(
        &self,
        node_id: &str,
        decision: BlobAccessDecision,
        shares: &[ShareId],
    ) {
        let denied_spaces = self.deny.denied_spaces(node_id);
        let denied: std::collections::BTreeSet<ShareId> = denied_spaces
            .iter()
            .map(|share_id| ShareId::from_share_id(share_id))
            .collect();
        let (class, reason) = crate::space_shadow::classify(decision, shares, &denied);
        self.shadow.record(crate::space_shadow::ShadowSample::new(
            node_id,
            class,
            reason,
            shares.len(),
            denied.len(),
        ));
    }
}

// ── Blob auth handler ────────────────────────────────────────────────────────

/// Create an [`EventSender`] that intercepts blob requests for authorization.
///
/// Returns the sender (to pass to [`BlobsProtocol::new`]) and a
/// [`tokio::task::JoinHandle`] for the background authorization task.
pub fn create_blob_auth_sender(
    blob_share_index: BlobShareIndex,
    ticket_store: Arc<SqliteTicketStore>,
    internal: InternalBlobAllowList,
    shadow: ShadowInputs,
    v2: Option<Arc<crate::services::space_v2::SpaceV2Service>>,
) -> (EventSender, tokio::task::JoinHandle<()>) {
    let mask = EventMask {
        connected: ConnectMode::Intercept,
        get: RequestMode::Intercept,
        get_many: RequestMode::Intercept,
        push: RequestMode::Disabled,
        observe: ObserveMode::Intercept,
        throttle: Default::default(),
    };

    let (sender, rx) = EventSender::channel(64, mask);
    let handle = tokio::task::spawn(blob_auth_loop(
        rx,
        blob_share_index,
        ticket_store,
        internal,
        shadow,
        v2,
    ));
    (sender, handle)
}

async fn blob_auth_loop(
    mut rx: tokio::sync::mpsc::Receiver<ProviderMessage>,
    index: BlobShareIndex,
    ticket_store: Arc<SqliteTicketStore>,
    internal: InternalBlobAllowList,
    shadow: ShadowInputs,
    v2: Option<Arc<crate::services::space_v2::SpaceV2Service>>,
) {
    let mut connections = ConnectionMap::default();

    while let Some(msg) = rx.recv().await {
        match msg {
            ProviderMessage::ClientConnected(msg) => {
                if let Some(eid) = msg.inner.endpoint_id {
                    connections.inner.insert(msg.inner.connection_id, eid);
                }
                // Always accept connection (AuthHook already validates at
                // connection level).
                msg.tx.send(Ok(())).await.ok();
            }
            ProviderMessage::ClientConnectedNotify(msg) => {
                if let Some(eid) = msg.inner.endpoint_id {
                    connections.inner.insert(msg.inner.connection_id, eid);
                }
            }
            ProviderMessage::ConnectionClosed(msg) => {
                connections.inner.remove(&msg.inner.connection_id);
            }
            ProviderMessage::GetRequestReceived(msg) => {
                let hash = msg.inner.request.hash;
                let connection_id = msg.inner.connection_id;
                if !get_selects_root_blob(&msg.inner.request.ranges) {
                    warn!(
                        connection_id,
                        hash = %hash,
                        "blob request denied: range addresses collection children"
                    );
                    msg.tx.send(Err(AbortReason::Permission)).await.ok();
                    continue;
                }
                let decision = check_blob_access(
                    &connections,
                    connection_id,
                    &hash,
                    &index,
                    &ticket_store,
                    &internal,
                    v2.as_deref(),
                )
                .await;
                let allowed = decision
                    .as_ref()
                    .is_some_and(|(_, decision)| decision.is_allowed());
                if let Some((node_id, decision)) = &decision {
                    shadow.record(node_id, &hash, &index, *decision).await;
                }
                if allowed {
                    msg.tx.send(Ok(())).await.ok();
                } else {
                    msg.tx.send(Err(AbortReason::Permission)).await.ok();
                }
            }
            ProviderMessage::GetRequestReceivedNotify(_) => {
                // Notify-only variant, nothing to do.
            }
            ProviderMessage::GetManyRequestReceived(msg) => {
                // Authorize the whole batch: every hash is examined, and a
                // refusal is a single permission abort for the request.
                let connection_id = msg.inner.connection_id;
                if !get_many_selects_batch(&msg.inner.request) {
                    warn!(
                        connection_id,
                        hashes = msg.inner.request.hashes.len(),
                        "blob request denied: get_many ranges select outside the batch"
                    );
                    msg.tx.send(Err(AbortReason::Permission)).await.ok();
                    continue;
                }
                let hashes = &msg.inner.request.hashes;
                let allowed = match connections.inner.get(&connection_id) {
                    Some(endpoint_id) => {
                        authorize_blob_batch_v2(
                            &ticket_store,
                            &endpoint_id.to_string(),
                            hashes,
                            &index,
                            &internal,
                            v2.as_deref(),
                        )
                        .await
                    }
                    None => {
                        warn!(connection_id, "blob auth: unknown connection_id");
                        false
                    }
                };
                if let Some(endpoint_id) = connections.inner.get(&connection_id) {
                    shadow
                        .record_batch(&endpoint_id.to_string(), hashes, &index, allowed)
                        .await;
                }
                if allowed {
                    msg.tx.send(Ok(())).await.ok();
                } else {
                    warn!(
                        connection_id,
                        hashes = hashes.len(),
                        "blob batch request denied"
                    );
                    msg.tx.send(Err(AbortReason::Permission)).await.ok();
                }
            }
            ProviderMessage::GetManyRequestReceivedNotify(_) => {}
            ProviderMessage::PushRequestReceived(msg) => {
                // Push is disabled by mask, but reject if somehow received.
                msg.tx.send(Err(AbortReason::Permission)).await.ok();
            }
            ProviderMessage::PushRequestReceivedNotify(_) => {}
            ProviderMessage::ObserveRequestReceived(msg) => {
                // Observing a hash reveals its presence locally, so it obeys
                // the same grant policy as fetching it.
                let hash = msg.inner.request.hash;
                let decision = check_blob_access(
                    &connections,
                    msg.inner.connection_id,
                    &hash,
                    &index,
                    &ticket_store,
                    &internal,
                    v2.as_deref(),
                )
                .await;
                let allowed = decision
                    .as_ref()
                    .is_some_and(|(_, decision)| decision.is_allowed());
                if let Some((node_id, decision)) = &decision {
                    shadow.record(node_id, &hash, &index, *decision).await;
                }
                if allowed {
                    msg.tx.send(Ok(())).await.ok();
                } else {
                    msg.tx.send(Err(AbortReason::Permission)).await.ok();
                }
            }
            ProviderMessage::ObserveRequestReceivedNotify(_) => {}
            ProviderMessage::Throttle(msg) => {
                msg.tx.send(Ok(())).await.ok();
            }
        }
    }
    debug!("blob auth loop exited — event channel closed");
}

/// Check whether the peer on `connection_id` should be allowed to fetch `hash`.
///
/// Deny-by-default: see [`authorize_blob_access`] for the policy.
#[allow(clippy::too_many_arguments)]
async fn check_blob_access(
    connections: &ConnectionMap,
    connection_id: u64,
    hash: &Hash,
    index: &BlobShareIndex,
    ticket_store: &SqliteTicketStore,
    internal: &InternalBlobAllowList,
    v2: Option<&crate::services::space_v2::SpaceV2Service>,
) -> Option<(String, BlobAccessDecision)> {
    let Some(endpoint_id) = connections.inner.get(&connection_id) else {
        warn!(connection_id, "blob auth: unknown connection_id");
        return None;
    };
    let node_id = endpoint_id.to_string();
    let decision =
        authorize_blob_access_v2(ticket_store, &node_id, hash, index, internal, v2).await;
    if !decision.is_allowed() {
        warn!(
            connection_id,
            hash = %hash,
            reason = decision.reason(),
            "blob request denied"
        );
    }
    Some((node_id, decision))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh_blobs::protocol::{ChunkRanges, GetRequest};

    #[tokio::test]
    async fn blob_share_index_tracks_hashes() {
        let index = BlobShareIndex::new();
        let hash = Hash::from([1u8; 32]);

        assert!(index.shares_for_hash(&hash).await.is_empty());

        index.register(hash, "share-a").await;
        let shares = index.shares_for_hash(&hash).await;
        assert_eq!(shares.len(), 1);
        assert!(shares.contains(&ShareId::from_share_id("share-a")));

        index.register(hash, "share-b").await;
        let shares = index.shares_for_hash(&hash).await;
        assert_eq!(shares.len(), 2);
    }

    #[tokio::test]
    async fn blob_share_index_batch_register() {
        let index = BlobShareIndex::new();
        let hashes = vec![Hash::from([1u8; 32]), Hash::from([2u8; 32])];

        index.register_batch(&hashes, "share-x").await;
        assert!(
            index
                .shares_for_hash(&hashes[0])
                .await
                .contains(&ShareId::from_share_id("share-x"))
        );
        assert!(
            index
                .shares_for_hash(&hashes[1])
                .await
                .contains(&ShareId::from_share_id("share-x"))
        );
    }

    #[tokio::test]
    async fn deregister_share_removes_entries() {
        let index = BlobShareIndex::new();
        let hash_a = Hash::from([1u8; 32]);
        let hash_b = Hash::from([2u8; 32]);

        index.register(hash_a, "share-a").await;
        index.register(hash_a, "share-b").await;
        index.register(hash_b, "share-a").await;

        index.deregister_share("share-a").await;

        let shares_a = index.shares_for_hash(&hash_a).await;
        assert_eq!(shares_a.len(), 1);
        assert!(shares_a.contains(&ShareId::from_share_id("share-b")));

        assert!(index.shares_for_hash(&hash_b).await.is_empty());
    }

    #[tokio::test]
    async fn replace_share_evicts_stale_hashes() {
        let index = BlobShareIndex::new();
        let hash_a = Hash::from([1u8; 32]);
        let hash_b = Hash::from([2u8; 32]);
        let hash_c = Hash::from([3u8; 32]);

        // Initial sync: share-x has hash_a and hash_b
        index.register_batch(&[hash_a, hash_b], "share-x").await;
        assert_eq!(index.hash_count().await, 2);

        // Second sync: share-x now has hash_b and hash_c (hash_a was deleted)
        index.replace_share("share-x", &[hash_b, hash_c]).await;

        // hash_a should be gone (stale)
        assert!(index.shares_for_hash(&hash_a).await.is_empty());
        // hash_b should still be tracked
        assert!(
            index
                .shares_for_hash(&hash_b)
                .await
                .contains(&ShareId::from_share_id("share-x"))
        );
        // hash_c should be added
        assert!(
            index
                .shares_for_hash(&hash_c)
                .await
                .contains(&ShareId::from_share_id("share-x"))
        );
        assert_eq!(index.hash_count().await, 2);
    }

    #[tokio::test]
    async fn replace_share_preserves_other_shares() {
        let index = BlobShareIndex::new();
        let hash = Hash::from([1u8; 32]);

        // hash is in both share-a and share-b
        index.register(hash, "share-a").await;
        index.register(hash, "share-b").await;

        // Replace share-a with no hashes (share-a no longer has this hash)
        index.replace_share("share-a", &[]).await;

        // hash should still be tracked for share-b
        let shares = index.shares_for_hash(&hash).await;
        assert_eq!(shares.len(), 1);
        assert!(shares.contains(&ShareId::from_share_id("share-b")));
    }

    #[tokio::test]
    async fn sharding_distributes_hashes() {
        let index = BlobShareIndex::new();
        // Create hashes that map to different shards (different first bytes)
        for i in 0u8..32 {
            let mut bytes = [0u8; 32];
            bytes[0] = i;
            let hash = Hash::from(bytes);
            index.register(hash, "share-1").await;
        }
        assert_eq!(index.hash_count().await, 32);
    }

    #[tokio::test]
    async fn duplicate_register_is_idempotent() {
        let index = BlobShareIndex::new();
        let hash = Hash::from([1u8; 32]);

        index.register(hash, "share-a").await;
        index.register(hash, "share-a").await;
        index.register(hash, "share-a").await;

        let shares = index.shares_for_hash(&hash).await;
        assert_eq!(shares.len(), 1);
    }

    #[test]
    fn get_must_select_the_root_blob_only() {
        let hash = Hash::from([7u8; 32]);

        assert!(get_selects_root_blob(&GetRequest::blob(hash).ranges));
        // A collection request selects the root and every child.
        assert!(!get_selects_root_blob(&GetRequest::all(hash).ranges));
        // The child of a hash sequence: offset 1, nothing at offset 0.
        assert!(!get_selects_root_blob(&ChunkRangesSeq::from_ranges([
            ChunkRanges::empty(),
            ChunkRanges::all()
        ])));
        // A whole range spec that repeats past the root addresses children too.
        assert!(!get_selects_root_blob(
            &ChunkRangesSeq::from_ranges_infinite([ChunkRanges::all()])
        ));
    }

    #[test]
    fn get_many_ranges_must_stay_inside_the_batch() {
        let a = Hash::from([8u8; 32]);
        let b = Hash::from([9u8; 32]);

        let batch: GetManyRequest = [a, b].into_iter().collect();
        assert!(get_many_selects_batch(&batch));
        let single: GetManyRequest = [a].into_iter().collect();
        assert!(get_many_selects_batch(&single));

        let beyond_batch = GetManyRequest::new(
            vec![a],
            ChunkRangesSeq::from_ranges([ChunkRanges::empty(), ChunkRanges::all()]),
        );
        assert!(!get_many_selects_batch(&beyond_batch));
        let repeating = GetManyRequest::new(
            vec![a],
            ChunkRangesSeq::from_ranges_infinite([ChunkRanges::all()]),
        );
        assert!(!get_many_selects_batch(&repeating));
    }

    const HEX_SHARE_A: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const HEX_SHARE_B: &str = "2222222222222222222222222222222222222222222222222222222222222222";
    const TEST_PEER: &str = "peer-batch-test";

    async fn grant_peer_share(store: &SqliteTicketStore, node_id: &str, share_id: &str) {
        use crate::domain::peer_reducer::PeerEvent;
        use crate::store::event_emitter::{emit_strict, peer_event};
        emit_strict(
            store,
            &[peer_event(
                node_id,
                PeerEvent::GrantCreated {
                    node_id: node_id.to_string(),
                    share_id: share_id.to_string(),
                    capability: "Read".to_string(),
                    entitlement_id: None,
                    grant_id: crate::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            )],
        )
        .await
        .expect("emit grant");
    }

    #[tokio::test]
    async fn authorize_blob_batch_queries_grants_once_for_multi_and_duplicate_hashes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
            .await
            .expect("load ticket store");
        let index = BlobShareIndex::new();
        let internal = InternalBlobAllowList::new();

        let h1 = Hash::from([10u8; 32]);
        let h2 = Hash::from([11u8; 32]);
        let h3 = Hash::from([12u8; 32]);
        index.register_batch(&[h1, h2, h3], HEX_SHARE_A).await;
        grant_peer_share(&store, TEST_PEER, HEX_SHARE_A).await;

        let grants_before = store.grant_projections();
        let lookups_before = index.share_lookups();
        assert!(
            authorize_blob_batch(&store, TEST_PEER, &[h1, h2, h3, h1, h2], &index, &internal).await
        );
        assert_eq!(store.grant_projections() - grants_before, 1);
        assert_eq!(index.share_lookups() - lookups_before, 5);
    }

    #[tokio::test]
    async fn authorize_blob_batch_empty_and_all_internal_skip_store_query() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("tickets.sqlite3");
        let store = SqliteTicketStore::load(db_path.clone())
            .await
            .expect("load ticket store");
        let index = BlobShareIndex::new();
        let internal = InternalBlobAllowList::new();
        let int_h1 = Hash::from([20u8; 32]);
        let int_h2 = Hash::from([21u8; 32]);
        internal.allow(int_h1);
        internal.allow(int_h2);

        // Break the event store table: empty and all-internal batches must still
        // succeed with zero SQLite queries.
        let conn = rusqlite::Connection::open(&db_path).expect("open sqlite");
        conn.execute("DROP TABLE events", []).expect("drop events");

        let grants_before = store.grant_projections();
        let lookups_before = index.share_lookups();
        assert!(authorize_blob_batch(&store, TEST_PEER, &[], &index, &internal).await);
        assert_eq!(store.grant_projections() - grants_before, 0);
        assert_eq!(index.share_lookups() - lookups_before, 0);

        let grants_before = store.grant_projections();
        let lookups_before = index.share_lookups();
        assert!(
            authorize_blob_batch(&store, TEST_PEER, &[int_h1, int_h2], &index, &internal).await
        );
        assert_eq!(store.grant_projections() - grants_before, 0);
        assert_eq!(index.share_lookups() - lookups_before, 0);
    }

    #[tokio::test]
    async fn authorize_blob_batch_mixed_internal_and_tracked_queries_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
            .await
            .expect("load ticket store");
        let index = BlobShareIndex::new();
        let internal = InternalBlobAllowList::new();

        let h_int = Hash::from([30u8; 32]);
        let h_tracked = Hash::from([31u8; 32]);
        internal.allow(h_int);
        index.register(h_tracked, HEX_SHARE_A).await;
        grant_peer_share(&store, TEST_PEER, HEX_SHARE_A).await;

        for batch in [&[h_int, h_tracked], &[h_tracked, h_int]] {
            let grants_before = store.grant_projections();
            let lookups_before = index.share_lookups();
            assert!(authorize_blob_batch(&store, TEST_PEER, batch, &index, &internal).await);
            assert_eq!(store.grant_projections() - grants_before, 1);
            assert_eq!(index.share_lookups() - lookups_before, 1);
        }
    }

    #[tokio::test]
    async fn authorize_blob_batch_denies_without_early_exit_regardless_of_position() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
            .await
            .expect("load ticket store");
        let index = BlobShareIndex::new();
        let internal = InternalBlobAllowList::new();

        let allowed = Hash::from([40u8; 32]);
        let ungranted = Hash::from([41u8; 32]);
        let unknown = Hash::from([42u8; 32]);
        index.register(allowed, HEX_SHARE_A).await;
        index.register(ungranted, HEX_SHARE_B).await;
        grant_peer_share(&store, TEST_PEER, HEX_SHARE_A).await;

        for batch in [[unknown, allowed, ungranted], [allowed, ungranted, unknown]] {
            let grants_before = store.grant_projections();
            let lookups_before = index.share_lookups();
            assert!(!authorize_blob_batch(&store, TEST_PEER, &batch, &index, &internal).await);
            assert_eq!(store.grant_projections() - grants_before, 1);
            assert_eq!(index.share_lookups() - lookups_before, 3);
        }
    }

    #[tokio::test]
    async fn authorize_blob_batch_fails_closed_on_store_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("tickets.sqlite3");
        let store = SqliteTicketStore::load(db_path.clone())
            .await
            .expect("load ticket store");
        let index = BlobShareIndex::new();
        let internal = InternalBlobAllowList::new();

        let h_int = Hash::from([50u8; 32]);
        let h1 = Hash::from([51u8; 32]);
        let h2 = Hash::from([52u8; 32]);
        internal.allow(h_int);
        index.register(h1, HEX_SHARE_A).await;
        grant_peer_share(&store, TEST_PEER, HEX_SHARE_A).await;

        let conn = rusqlite::Connection::open(&db_path).expect("open sqlite");
        conn.execute("DROP TABLE events", []).expect("drop events");

        let grants_before = store.grant_projections();
        assert!(!authorize_blob_batch(&store, TEST_PEER, &[h1, h2], &index, &internal).await);
        assert_eq!(store.grant_projections() - grants_before, 1);

        let grants_before = store.grant_projections();
        assert!(!authorize_blob_batch(&store, TEST_PEER, &[h_int, h1], &index, &internal).await);
        assert_eq!(store.grant_projections() - grants_before, 1);
    }

    #[tokio::test]
    async fn authorize_blob_batch_reflects_grant_revocation_immediately() {
        use crate::domain::peer_reducer::PeerEvent;
        use crate::store::event_emitter::{emit_strict, peer_event};

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
            .await
            .expect("load ticket store");
        let index = BlobShareIndex::new();
        let internal = InternalBlobAllowList::new();

        let h1 = Hash::from([60u8; 32]);
        let h2 = Hash::from([61u8; 32]);
        index.register_batch(&[h1, h2], HEX_SHARE_A).await;
        grant_peer_share(&store, TEST_PEER, HEX_SHARE_A).await;

        let grants_before = store.grant_projections();
        assert!(authorize_blob_batch(&store, TEST_PEER, &[h1, h2], &index, &internal).await);
        assert_eq!(store.grant_projections() - grants_before, 1);

        emit_strict(
            &store,
            &[peer_event(
                TEST_PEER,
                PeerEvent::GrantRevoked {
                    node_id: TEST_PEER.to_string(),
                    share_id: HEX_SHARE_A.to_string(),
                },
            )],
        )
        .await
        .expect("emit revocation");

        let grants_before = store.grant_projections();
        assert!(!authorize_blob_batch(&store, TEST_PEER, &[h1, h2], &index, &internal).await);
        assert_eq!(store.grant_projections() - grants_before, 1);
    }

    #[tokio::test]
    async fn authorize_blob_batch_multi_share_and_non_hex_share_id() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
            .await
            .expect("load ticket store");
        let index = BlobShareIndex::new();
        let internal = InternalBlobAllowList::new();

        let h1 = Hash::from([70u8; 32]);
        index.register(h1, "share-alpha").await;
        index.register(h1, "share-beta").await;
        grant_peer_share(&store, TEST_PEER, "share-beta").await;

        let grants_before = store.grant_projections();
        assert!(authorize_blob_batch(&store, TEST_PEER, &[h1], &index, &internal).await);
        assert_eq!(store.grant_projections() - grants_before, 1);
    }
}
