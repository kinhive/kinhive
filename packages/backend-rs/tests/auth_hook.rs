//! Integration tests for the [`AuthHook`] `EndpointHooks` implementation.
//!
//! These tests spin up **real Iroh QUIC endpoints** (relay disabled, local
//! UDP only) to exercise the full connection-establishment path including the
//! `after_handshake` callback.
//!
//! # What is tested
//! * **Strict mode – unknown peer** → connection is rejected (error from
//!   `connect()` or the connection closes immediately after being opened).
//! * **Strict mode – whitelisted peer** → connection is accepted and stays
//!   open.
//! * **Open mode** → all peers are accepted regardless of the whitelist.
//! * **Whitelist sharing across clones** → `allow()` on one clone is visible
//!   to another clone via the shared `Arc`.

use std::time::Duration;

use backend_rs::auth::AuthHook;
use iroh::{
    Endpoint, RelayMode,
    endpoint::VarInt,
    protocol::{AcceptError, ProtocolHandler, Router},
};
use iroh::endpoint::Connection;

/// Synthetic ALPN used only for these tests.  It IS in the hook's managed
/// list so the whitelist is actually enforced.
const TEST_ALPN: &[u8] = b"/kinhive/auth-hook-test/1";

// ── Minimal no-op protocol handler ───────────────────────────────────────────

/// Accepts connections and silently drains any incoming uni-streams, then
/// returns.  Keeps the server-side accept loop alive without doing real work.
#[derive(Debug, Clone)]
struct DrainHandler;

impl ProtocolHandler for DrainHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        loop {
            match conn.accept_uni().await {
                Ok(mut recv) => {
                    let _ = recv.read_to_end(65_536).await;
                }
                Err(_) => break,
            }
        }
        Ok(())
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

struct TestServer {
    router: Router,
    auth: AuthHook,
}

impl TestServer {
    /// Spin up a local iroh server with the given `AuthHook`.
    async fn start(auth: AuthHook) -> anyhow::Result<Self> {
        let ep = Endpoint::empty_builder(RelayMode::Disabled)
            .hooks(auth.clone())
            .bind()
            .await?;

        let router = Router::builder(ep)
            .accept(TEST_ALPN, DrainHandler)
            .spawn();

        Ok(Self { router, auth })
    }

    fn addr(&self) -> iroh::EndpointAddr {
        self.router.endpoint().addr()
    }

    async fn shutdown(self) -> anyhow::Result<()> {
        Ok(self.router.shutdown().await?)
    }
}

async fn make_client() -> anyhow::Result<Endpoint> {
    Ok(Endpoint::empty_builder(RelayMode::Disabled).bind().await?)
}

/// Connect `client` to `server_addr` using `TEST_ALPN`.
///
/// Returns `Ok(true)` when the connection succeeds AND stays open,
/// `Ok(false)` when it is rejected (immediately refused or immediately
/// closed by the server).
async fn try_connect(client: &Endpoint, server_addr: iroh::EndpointAddr) -> bool {
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        client.connect(server_addr, TEST_ALPN),
    )
    .await;

    match result {
        Err(_elapsed) => {
            // connect() itself timed out – treat as rejection
            false
        }
        Ok(Err(_conn_err)) => {
            // QUIC/TLS-level rejection (hook fired before handshake completed)
            false
        }
        Ok(Ok(conn)) => {
            // Handshake completed on the client side; but the server may have
            // already sent a close frame.  Give it a moment to propagate.
            tokio::time::sleep(Duration::from_millis(150)).await;

            match conn.close_reason() {
                Some(_) => {
                    // Server closed the connection → rejection
                    false
                }
                None => {
                    // Connection is still alive → accepted
                    conn.close(VarInt::from_u32(0), b"test done");
                    true
                }
            }
        }
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

/// In strict mode, a peer NOT on the whitelist must be rejected.
#[tokio::test]
async fn strict_mode_rejects_unknown_peer() -> anyhow::Result<()> {
    let auth = AuthHook::with_managed_alpns(true, &[TEST_ALPN]);
    let server = TestServer::start(auth).await?;
    let client = make_client().await?;

    let accepted = try_connect(&client, server.addr()).await;
    assert!(
        !accepted,
        "strict mode should reject an unwhitelisted peer"
    );

    client.close().await;
    server.shutdown().await
}

/// After `allow()`, the same peer must be accepted.
#[tokio::test]
async fn strict_mode_accepts_whitelisted_peer() -> anyhow::Result<()> {
    let auth = AuthHook::with_managed_alpns(true, &[TEST_ALPN]);
    let server = TestServer::start(auth).await?;
    let client = make_client().await?;
    let client_id = client.id();

    // Whitelist the client BEFORE connecting.
    server.auth.allow(client_id);

    let accepted = try_connect(&client, server.addr()).await;
    assert!(accepted, "whitelisted peer should be accepted");

    client.close().await;
    server.shutdown().await
}

/// In open mode, every peer is accepted regardless of the whitelist.
#[tokio::test]
async fn open_mode_accepts_all_peers() -> anyhow::Result<()> {
    let auth = AuthHook::with_managed_alpns(false, &[TEST_ALPN]); // strict=false
    let server = TestServer::start(auth).await?;
    let client = make_client().await?;

    // No whitelist entry – but open mode so it must still succeed.
    let accepted = try_connect(&client, server.addr()).await;
    assert!(accepted, "open mode should accept any peer");

    client.close().await;
    server.shutdown().await
}

/// Whitelisting through one clone must also be seen through another clone
/// (they share the backing `Arc`).
#[tokio::test]
async fn whitelist_change_visible_across_clones() -> anyhow::Result<()> {
    let auth1 = AuthHook::with_managed_alpns(true, &[TEST_ALPN]);
    let auth2 = auth1.clone(); // shared Arc
    let server = TestServer::start(auth1).await?;
    let client = make_client().await?;
    let client_id = client.id();

    // Allow through the *second* handle.
    auth2.allow(client_id);

    // The server uses the *first* handle (installed on the endpoint) – it
    // should now see the peer as whitelisted.
    let accepted = try_connect(&client, server.addr()).await;
    assert!(
        accepted,
        "clone sharing: allow() on one handle is visible to endpoint hook"
    );

    client.close().await;
    server.shutdown().await
}

/// A connection on an ALPN NOT in the managed list must always be accepted,
/// even in strict mode with an empty whitelist.
#[tokio::test]
async fn unmanaged_alpn_always_passes_through() -> anyhow::Result<()> {
    const OTHER_ALPN: &[u8] = b"/kinhive/other/1";

    // Server manages TEST_ALPN only.  We register OTHER_ALPN as a handler so
    // the TLS handshake succeeds.
    let auth = AuthHook::with_managed_alpns(true, &[TEST_ALPN]);
    let ep = Endpoint::empty_builder(RelayMode::Disabled)
        .hooks(auth)
        .bind()
        .await?;
    let router = Router::builder(ep)
        .accept(TEST_ALPN, DrainHandler)
        .accept(OTHER_ALPN, DrainHandler)
        .spawn();

    let client = make_client().await?;
    let server_addr = router.endpoint().addr();

    // Connect with the unmanaged ALPN – should succeed with empty whitelist.
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        client.connect(server_addr, OTHER_ALPN),
    )
    .await;

    let accepted = match result {
        Ok(Ok(conn)) => {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let open = conn.close_reason().is_none();
            conn.close(VarInt::from_u32(0), b"done");
            open
        }
        Ok(Err(_)) | Err(_) => false,
    };

    assert!(
        accepted,
        "connection on an unmanaged ALPN should bypass whitelist enforcement"
    );

    client.close().await;
    Ok(router.shutdown().await?)
}
