//! Connection authentication hook for the Iroh endpoint.
//!
//! Implements [`EndpointHooks`] to provide a peer whitelist at the network
//! layer. This is defence-in-depth on top of iroh-docs' internal ticket
//! validation.
//!
//! Unknown peers are always rejected on managed ALPNs. The only way to admit
//! a peer is via [`AuthHook::allow`], which is called automatically during the
//! ticket-join flow.
//!
//! # Populating the whitelist
//!
//! Call [`AuthHook::allow`] whenever a new trusted peer is identified.

use std::{
    collections::HashSet,
    sync::{Arc, RwLock},
};

use iroh::{
    EndpointId,
    endpoint::{AfterHandshakeOutcome, ConnectionInfo, EndpointHooks, VarInt},
};
use iroh_blobs::ALPN as BLOBS_ALPN;
use iroh_docs::ALPN as DOCS_ALPN;
use iroh_gossip::ALPN as GOSSIP_ALPN;

/// Default set of ALPNs whose connections are subject to whitelist enforcement.
const IROH_ALPNS: &[&[u8]] = &[DOCS_ALPN, BLOBS_ALPN, GOSSIP_ALPN];

/// Shared whitelist + hook handle.
///
/// Cheaply cloneable – all clones share the same underlying whitelist.
#[derive(Clone, Debug)]
pub struct AuthHook {
    whitelist: Arc<RwLock<HashSet<EndpointId>>>,
    /// ALPNs that this hook enforces (others are always accepted).
    managed_alpns: Arc<Vec<Vec<u8>>>,
}

impl AuthHook {
    /// Create a hook that manages the default iroh sub-protocol ALPNs.
    pub fn new() -> Self {
        Self::with_managed_alpns(IROH_ALPNS)
    }

    /// Create a hook with a custom set of managed ALPNs.
    ///
    /// Useful for testing with a synthetic ALPN without the full iroh protocol
    /// stack.
    pub fn with_managed_alpns(alpns: &[&[u8]]) -> Self {
        Self {
            whitelist: Arc::new(RwLock::new(HashSet::new())),
            managed_alpns: Arc::new(alpns.iter().map(|a| a.to_vec()).collect()),
        }
    }

    /// Add a peer's [`EndpointId`] to the whitelist.
    pub fn allow(&self, id: EndpointId) {
        let mut set = self.whitelist.write().expect("auth whitelist poisoned");
        if set.insert(id) {
            println!("[auth] Whitelisted peer: {}", id);
        }
    }

    /// Remove a peer's [`EndpointId`] from the whitelist.
    pub fn revoke(&self, id: EndpointId) -> bool {
        let mut set = self.whitelist.write().expect("auth whitelist poisoned");
        set.remove(&id)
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
    async fn after_handshake(&self, conn: &ConnectionInfo) -> AfterHandshakeOutcome {
        let alpn = conn.alpn();

        // Only enforce for managed ALPNs; pass others through.
        if !self.manages_alpn(alpn) {
            return AfterHandshakeOutcome::accept();
        }

        let remote_id = conn.remote_id();
        let alpn_str = String::from_utf8_lossy(alpn);

        let ok = self.is_allowed(&remote_id);
        if ok {
            println!(
                "[auth] Accepted iroh connection from {} on {}",
                remote_id, alpn_str
            );
        } else {
            println!(
                "[auth] REJECTED iroh connection from unknown peer {} on {}",
                remote_id, alpn_str
            );
        }

        if ok {
            AfterHandshakeOutcome::accept()
        } else {
            AfterHandshakeOutcome::Reject {
                error_code: VarInt::from_u32(403),
                reason: b"peer not whitelisted".to_vec(),
            }
        }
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
        assert!(!hook.manages_alpn(b"/custom/alpn/1"));
    }
}
