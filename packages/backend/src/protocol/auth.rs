//! Connection authentication hook for the Iroh endpoint.
//!
//! Implements [`EndpointHooks`] to provide an optional peer whitelist at the
//! network layer as defence-in-depth on top of iroh-docs' own capability
//! validation.
//!
//! # Modes
//!
//! * [`AuthMode::Open`] (default) — all peers that complete the TLS handshake
//!   are accepted.  Access control is fully delegated to iroh-docs' internal
//!   ticket/capability validation, which is the real security boundary.
//!   Revoking a peer removes its grants and leaves its live connection up:
//!   AUTH-022 puts the transport boundary in [`AuthMode::Strict`] only.
//!
//! * [`AuthMode::Strict`] — only explicitly whitelisted peers are accepted on
//!   the managed Iroh ALPNs.  Useful for closed networks where both sides are
//!   pre-configured.  **Note:** the ticket-join flow only whitelists the ticket
//!   issuer's node ID, not the joiner's, so the owner's node will reject the
//!   joiner's reverse sync connection unless you manually populate both sides.
//!   Enable with `IROH_PEER_WHITELIST=strict`.
//!
//! # Populating the whitelist
//!
//! Call [`AuthHook::allow`] whenever a new trusted peer is identified.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, RwLock},
};

use iroh::{
    EndpointId,
    endpoint::{AfterHandshakeOutcome, Connection, EndpointHooks, VarInt, WeakConnectionHandle},
};
use iroh_blobs::ALPN as BLOBS_ALPN;
use iroh_docs::ALPN as DOCS_ALPN;
use iroh_gossip::ALPN as GOSSIP_ALPN;

use crate::ticket_store::SqliteTicketStore;

/// Default set of ALPNs whose connections are subject to whitelist enforcement.
///
/// The Space control plane is managed like the content ALPNs: a window never
/// bypasses `AuthHook` (AUTH-044).
const IROH_ALPNS: &[&[u8]] = &[
    DOCS_ALPN,
    BLOBS_ALPN,
    GOSSIP_ALPN,
    kinhive_protocol::SPACE_ALPN,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthMode {
    Strict,
    Open,
}

/// Shared whitelist + hook handle.
///
/// Cheaply cloneable – all clones share the same underlying whitelist.
#[derive(Clone, Debug)]
pub struct AuthHook {
    whitelist: Arc<RwLock<HashSet<EndpointId>>>,
    mode: AuthMode,
    /// ALPNs that this hook enforces (others are always accepted).
    managed_alpns: Arc<Vec<Vec<u8>>>,
    /// Optional grant store for defence-in-depth grant checking in Strict mode.
    grant_store: Arc<RwLock<Option<Arc<SqliteTicketStore>>>>,
    /// Connection registry: tracks active connections per peer.
    ///
    /// Populated in both modes so [`AuthHook::live_connections`] can report a
    /// peer's transport path; only [`AuthHook::disconnect_peer`] acts on it,
    /// and closing connections is a Strict-mode action.
    connections: Arc<RwLock<HashMap<EndpointId, Vec<WeakConnectionHandle>>>>,
}

impl AuthHook {
    /// Create a hook that manages the default iroh sub-protocol ALPNs.
    /// Uses [`AuthMode::Open`]: all peers that complete the TLS handshake are
    /// accepted, with access control delegated to iroh-docs' capability layer.
    pub fn new() -> Self {
        Self::with_mode(AuthMode::Open)
    }

    /// Create a hook that allows all peers on managed ALPNs.
    pub fn open() -> Self {
        Self::with_mode(AuthMode::Open)
    }

    pub fn with_mode(mode: AuthMode) -> Self {
        Self::with_mode_and_managed_alpns(mode, IROH_ALPNS)
    }

    /// Create a hook with a custom set of managed ALPNs.
    ///
    /// Useful for testing with a synthetic ALPN without the full iroh protocol
    /// stack.
    pub fn with_managed_alpns(alpns: &[&[u8]]) -> Self {
        Self::with_mode_and_managed_alpns(AuthMode::Strict, alpns)
    }

    pub fn with_mode_and_managed_alpns(mode: AuthMode, alpns: &[&[u8]]) -> Self {
        Self {
            whitelist: Arc::new(RwLock::new(HashSet::new())),
            mode,
            managed_alpns: Arc::new(alpns.iter().map(|a| a.to_vec()).collect()),
            grant_store: Arc::new(RwLock::new(None)),
            connections: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn mode(&self) -> AuthMode {
        self.mode
    }

    /// Attach a grant store for defence-in-depth grant checking in Strict mode.
    ///
    /// When set, peers that pass the whitelist check are additionally verified
    /// to have at least one active grant.
    pub fn set_grant_store(&self, store: Arc<SqliteTicketStore>) {
        let mut gs = self.grant_store.write().expect("auth grant_store poisoned");
        *gs = Some(store);
    }

    /// Add a peer's [`EndpointId`] to the whitelist.
    pub fn allow(&self, id: EndpointId) {
        let mut set = self.whitelist.write().expect("auth whitelist poisoned");
        if set.insert(id) {
            tracing::info!(peer_id = %id, "whitelisted peer");
        }
    }

    /// Remove a peer's [`EndpointId`] from the whitelist.
    pub fn revoke(&self, id: EndpointId) -> bool {
        let mut set = self.whitelist.write().expect("auth whitelist poisoned");
        set.remove(&id)
    }

    /// Actively disconnect a peer by closing all tracked connections.
    ///
    /// Strict mode only: a revoked peer keeps its live transport in Open mode
    /// (AUTH-022), so this closes nothing there and returns 0.
    ///
    /// Returns the number of connections that were successfully closed.
    pub fn disconnect_peer(&self, id: &EndpointId) -> usize {
        if self.mode == AuthMode::Open {
            tracing::debug!(peer_id = %id, "open mode: revocation leaves live connections up");
            return 0;
        }
        let mut conns = self.connections.write().expect("auth connections poisoned");
        let handles = match conns.remove(id) {
            Some(h) => h,
            None => return 0,
        };

        let mut closed = 0;
        for weak in handles {
            if let Some(conn) = weak.upgrade() {
                conn.close(VarInt::from_u32(403), b"access revoked");
                closed += 1;
            }
        }
        if closed > 0 {
            tracing::info!(peer_id = %id, closed, "disconnected peer");
        }
        closed
    }

    /// Live connections to a peer, pruned of dead handles.
    ///
    /// Strong [`Connection`]s are safe to inspect (paths, ALPN) without keeping
    /// them alive past their natural lifetime. When no live handles remain for
    /// `id`, its entry is dropped so departed peers do not stay in the map.
    pub fn live_connections(&self, id: &EndpointId) -> Vec<Connection> {
        let mut conns = self.connections.write().expect("auth connections poisoned");
        let Some(handles) = conns.get_mut(id) else {
            return Vec::new();
        };
        let mut live = Vec::with_capacity(handles.len());
        handles.retain(|h| match h.upgrade() {
            Some(conn) => {
                live.push(conn);
                true
            }
            None => false,
        });
        if handles.is_empty() {
            conns.remove(id);
        }
        live
    }

    /// Record a connection for a peer (called from `after_handshake`).
    ///
    /// Sweeps dead weak handles across all tracked peers so ephemeral
    /// connecting `EndpointId`s in Open mode cannot grow the map without bound.
    fn track_connection(&self, id: EndpointId, handle: WeakConnectionHandle) {
        let mut conns = self.connections.write().expect("auth connections poisoned");
        conns.retain(|_, handles| {
            handles.retain(|h| h.upgrade().is_some());
            !handles.is_empty()
        });
        conns.entry(id).or_default().push(handle);
    }

    /// Number of peer entries currently present in the connection registry.
    ///
    /// Exposed so tests can assert that departed peers do not accumulate empty
    /// or dead map entries over the node's lifetime.
    pub fn tracked_connection_peers(&self) -> usize {
        self.connections
            .read()
            .expect("auth connections poisoned")
            .len()
    }

    /// Return the number of whitelisted peers.
    pub fn peer_count(&self) -> usize {
        self.whitelist
            .read()
            .expect("auth whitelist poisoned")
            .len()
    }

    /// Return whether a given peer is whitelisted.
    pub fn is_allowed(&self, id: &EndpointId) -> bool {
        self.whitelist
            .read()
            .expect("auth whitelist poisoned")
            .contains(id)
    }

    fn manages_alpn(&self, alpn: &[u8]) -> bool {
        self.managed_alpns.iter().any(|a| a.as_slice() == alpn)
    }
}

impl Default for AuthHook {
    fn default() -> Self {
        Self::new()
    }
}

impl EndpointHooks for AuthHook {
    async fn after_handshake(&self, conn: &Connection) -> AfterHandshakeOutcome {
        let alpn = conn.alpn();

        // Only enforce for managed ALPNs; pass others through.
        if !self.manages_alpn(alpn) {
            return AfterHandshakeOutcome::accept();
        }

        let remote_id = conn.remote_id();
        let alpn_str = String::from_utf8_lossy(alpn);

        if self.mode == AuthMode::Open {
            // Tracked so `live_connections` can report this peer's path.
            self.track_connection(remote_id, conn.weak_handle());
            tracing::debug!(peer_id = %remote_id, alpn = %alpn_str, "accepted connection (open mode)");
            return AfterHandshakeOutcome::accept();
        }

        let ok = self.is_allowed(&remote_id);
        if !ok {
            tracing::warn!(peer_id = %remote_id, alpn = %alpn_str, "rejected connection: unknown peer");
            return AfterHandshakeOutcome::Reject {
                error_code: VarInt::from_u32(403),
                reason: b"peer not whitelisted".to_vec(),
            };
        }

        // Defence-in-depth: when a grant store is attached, verify the peer
        // still has at least one active grant.
        let store = self
            .grant_store
            .read()
            .expect("auth grant_store poisoned")
            .clone();
        if let Some(store) = store {
            let node_id = remote_id.to_string();
            let has_grant = store
                .projected_peer_grants_for_node(&node_id)
                .await
                .unwrap_or_default();
            if has_grant.is_empty() {
                tracing::warn!(peer_id = %remote_id, alpn = %alpn_str, "rejected connection: no active grants");
                return AfterHandshakeOutcome::Reject {
                    error_code: VarInt::from_u32(403),
                    reason: b"no active grants".to_vec(),
                };
            }
        }

        // Tracked so `live_connections` can report this peer's path and
        // `disconnect_peer` can close it in this mode.
        self.track_connection(remote_id, conn.weak_handle());
        tracing::debug!(peer_id = %remote_id, alpn = %alpn_str, "accepted connection");
        AfterHandshakeOutcome::accept()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    fn make_id(seed: u8) -> EndpointId {
        SecretKey::from_bytes(&[seed; 32]).public()
    }

    // ── Whitelist logic ───────────────────────────────────────────────────────

    #[test]
    fn starts_empty() {
        let hook = AuthHook::new();
        assert_eq!(hook.peer_count(), 0);
    }

    #[test]
    fn allow_adds_peer() {
        let hook = AuthHook::new();
        let id = make_id(1);

        assert!(!hook.is_allowed(&id));
        hook.allow(id);
        assert!(hook.is_allowed(&id));
        assert_eq!(hook.peer_count(), 1);
    }

    #[test]
    fn allow_is_idempotent() {
        let hook = AuthHook::new();
        let id = make_id(2);

        hook.allow(id);
        hook.allow(id); // duplicate should be a no-op
        assert_eq!(hook.peer_count(), 1);
    }

    #[test]
    fn multiple_peers_tracked_independently() {
        let hook = AuthHook::new();
        let a = make_id(3);
        let b = make_id(4);
        let c = make_id(5);

        hook.allow(a);
        hook.allow(b);

        assert!(hook.is_allowed(&a));
        assert!(hook.is_allowed(&b));
        assert!(!hook.is_allowed(&c));
        assert_eq!(hook.peer_count(), 2);
    }

    #[test]
    fn clone_shares_whitelist() {
        let hook = AuthHook::new();
        let hook2 = hook.clone();
        let id = make_id(6);

        hook.allow(id);

        // Both handles see the same state (shared Arc).
        assert_eq!(hook2.peer_count(), 1);
        assert!(hook2.is_allowed(&id));
    }

    // ── ALPN management ───────────────────────────────────────────────────────

    #[test]
    fn manages_alpn_matches_configured() {
        const TEST_ALPN: &[u8] = b"/test/1";
        let hook = AuthHook::with_managed_alpns(&[TEST_ALPN]);

        assert!(hook.manages_alpn(TEST_ALPN));
        assert!(!hook.manages_alpn(b"/other/1"));
    }

    #[test]
    fn default_hook_manages_iroh_alpns() {
        let hook = AuthHook::new();
        assert!(hook.manages_alpn(DOCS_ALPN));
        assert!(hook.manages_alpn(BLOBS_ALPN));
        assert!(hook.manages_alpn(GOSSIP_ALPN));
        assert!(hook.manages_alpn(kinhive_protocol::SPACE_ALPN));
        assert!(!hook.manages_alpn(b"/custom/alpn/1"));
    }

    // ── Connection registry ───────────────────────────────────────────────────

    #[test]
    fn disconnect_unknown_peer_returns_zero() {
        let hook = AuthHook::new();
        let id = make_id(10);
        assert_eq!(hook.disconnect_peer(&id), 0);
    }

    #[test]
    fn revoke_and_disconnect_combination() {
        let hook = AuthHook::with_mode(AuthMode::Strict);
        let id = make_id(11);
        hook.allow(id);
        assert!(hook.is_allowed(&id));

        // Revoke removes from whitelist
        assert!(hook.revoke(id));
        assert!(!hook.is_allowed(&id));

        // Disconnect returns 0 (no tracked connections in unit test)
        assert_eq!(hook.disconnect_peer(&id), 0);
    }
}
