//! Connection authentication hook for the Iroh endpoint.
//!
//! Implements [`EndpointHooks`] to provide a peer whitelist at the network
//! layer. This is defence-in-depth on top of iroh-docs' internal ticket
//! validation.
//!
//! # Modes
//!
//! * **Open mode** (default) – all peers are accepted and logged.
//! * **Strict mode** (`kinhive_STRICT_AUTH=1`) – only explicitly whitelisted
//!   node IDs are accepted on managed ALPNs.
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
    /// When `true`, connections from unknown peers on managed ALPNs are rejected.
    pub strict: bool,
    /// ALPNs that this hook enforces (others are always accepted).
    managed_alpns: Arc<Vec<Vec<u8>>>,
}

impl AuthHook {
    /// Create a hook that manages the default iroh sub-protocol ALPNs.
    pub fn new(strict: bool) -> Self {
        Self::with_managed_alpns(strict, IROH_ALPNS)
    }

    /// Create a hook with a custom set of managed ALPNs.
    ///
    /// Useful for testing with a synthetic ALPN without the full iroh protocol
    /// stack.
    pub fn with_managed_alpns(strict: bool, alpns: &[&[u8]]) -> Self {
        Self {
            whitelist: Arc::new(RwLock::new(HashSet::new())),
            strict,
            managed_alpns: Arc::new(alpns.iter().map(|a| a.to_vec()).collect()),
        }
    }

    /// Convenience constructor that reads `kinhive_STRICT_AUTH` from the
    /// environment. Any non-empty, non-zero value enables strict mode.
    pub fn from_env() -> Self {
        let strict = std::env::var("kinhive_STRICT_AUTH")
            .map(|v| !v.is_empty() && v != "0")
            .unwrap_or(false);
        if strict {
            println!(
                "[auth] Strict mode enabled – only whitelisted peers may connect via iroh protocols."
            );
        } else {
            println!(
                "[auth] Open mode – all peers accepted (set kinhive_STRICT_AUTH=1 to enable strict mode)."
            );
        }
        Self::new(strict)
    }

    /// Add a peer's [`EndpointId`] to the whitelist.
    pub fn allow(&self, id: EndpointId) {
        let mut set = self.whitelist.write().expect("auth whitelist poisoned");
        if set.insert(id) {
            println!("[auth] Whitelisted peer: {}", id);
        }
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

impl EndpointHooks for AuthHook {
    async fn after_handshake(&self, conn: &ConnectionInfo) -> AfterHandshakeOutcome {
        let alpn = conn.alpn();

        // Only enforce for managed ALPNs; pass others through.
        if !self.manages_alpn(alpn) {
            return AfterHandshakeOutcome::accept();
        }

        let remote_id = conn.remote_id();
        let alpn_str = String::from_utf8_lossy(alpn);

        let accepted = if self.strict {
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
            ok
        } else {
            println!(
                "[auth] Accepted iroh connection from {} on {} (open mode)",
                remote_id, alpn_str
            );
            true
        };

        if accepted {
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
        let hook = AuthHook::new(true);
        assert_eq!(hook.peer_count(), 0);
    }

    #[test]
    fn allow_adds_peer() {
        let hook = AuthHook::new(true);
        let id = make_id(1);

        assert!(!hook.is_allowed(&id));
        hook.allow(id);
        assert!(hook.is_allowed(&id));
        assert_eq!(hook.peer_count(), 1);
    }

    #[test]
    fn allow_is_idempotent() {
        let hook = AuthHook::new(true);
        let id = make_id(2);

        hook.allow(id);
        hook.allow(id); // duplicate should be a no-op
        assert_eq!(hook.peer_count(), 1);
    }

    #[test]
    fn multiple_peers_tracked_independently() {
        let hook = AuthHook::new(true);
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
        let hook = AuthHook::new(true);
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
        let hook = AuthHook::with_managed_alpns(true, &[TEST_ALPN]);

        assert!(hook.manages_alpn(TEST_ALPN));
        assert!(!hook.manages_alpn(b"/other/1"));
    }

    #[test]
    fn default_hook_manages_iroh_alpns() {
        let hook = AuthHook::new(true);
        assert!(hook.manages_alpn(DOCS_ALPN));
        assert!(hook.manages_alpn(BLOBS_ALPN));
        assert!(hook.manages_alpn(GOSSIP_ALPN));
        assert!(!hook.manages_alpn(b"/custom/alpn/1"));
    }

    // ── Mode detection ────────────────────────────────────────────────────────

    #[test]
    fn open_mode_flag() {
        let open = AuthHook::new(false);
        let strict = AuthHook::new(true);
        assert!(!open.strict);
        assert!(strict.strict);
    }
}
