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

use iroh::endpoint::Connection;
use iroh::{
    Endpoint,
    endpoint::VarInt,
    protocol::{AcceptError, ProtocolHandler, Router},
};
use kinhive_backend::auth::{AuthHook, AuthMode};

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
        while let Ok(mut recv) = conn.accept_uni().await {
            let _ = recv.read_to_end(65_536).await;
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
        let ep = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .hooks(auth.clone())
            .bind()
            .await?;

        let router = Router::builder(ep).accept(TEST_ALPN, DrainHandler).spawn();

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
    Ok(Endpoint::builder(iroh::endpoint::presets::Minimal)
        .bind()
        .await?)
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

/// An unknown peer must be rejected.
/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn rejects_unknown_peer() -> anyhow::Result<()> {
    let auth = AuthHook::with_managed_alpns(&[TEST_ALPN]);
    let server = TestServer::start(auth).await?;
    let client = make_client().await?;

    let accepted = try_connect(&client, server.addr()).await;
    assert!(!accepted, "unknown peer must be rejected");

    client.close().await;
    server.shutdown().await
}

/// After `allow()`, the same peer must be accepted.
/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn accepts_whitelisted_peer() -> anyhow::Result<()> {
    let auth = AuthHook::with_managed_alpns(&[TEST_ALPN]);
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

/// Whitelisting through one clone must also be seen through another clone
/// (they share the backing `Arc`).
#[tokio::test]
async fn whitelist_change_visible_across_clones() -> anyhow::Result<()> {
    let auth1 = AuthHook::with_managed_alpns(&[TEST_ALPN]);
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

/// Open mode should accept peers even when the whitelist is empty.
/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn open_mode_accepts_unknown_peer() -> anyhow::Result<()> {
    let auth = AuthHook::with_mode_and_managed_alpns(AuthMode::Open, &[TEST_ALPN]);
    let server = TestServer::start(auth).await?;
    let client = make_client().await?;

    let accepted = try_connect(&client, server.addr()).await;
    assert!(accepted, "open mode should accept unknown peers");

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
    let auth = AuthHook::with_managed_alpns(&[TEST_ALPN]);
    let ep = Endpoint::builder(iroh::endpoint::presets::Minimal)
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

// ── Revocation and the live transport (AUTH-022) ─────────────────────────────

/// Wait until the hook tracks a connection to `peer`, returning it.
async fn wait_for_tracked_connection(
    auth: &AuthHook,
    peer: iroh::EndpointId,
    timeout: Duration,
) -> Connection {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Some(conn) = auth.live_connections(&peer).into_iter().next() {
            return conn;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the hook never tracked a connection to the peer"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Wait until `conn` reports a close reason, up to `timeout`.
async fn wait_for_close(conn: &Connection, timeout: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if conn.close_reason().is_some() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    conn.close_reason().is_some()
}

/// Revoking a peer in open mode leaves its connection up.
/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-022]
#[tokio::test]
async fn open_mode_revocation_keeps_the_live_connection() -> anyhow::Result<()> {
    let auth = AuthHook::with_mode_and_managed_alpns(AuthMode::Open, &[TEST_ALPN]);
    let server = TestServer::start(auth).await?;
    let client = make_client().await?;
    let client_id = client.id();

    let conn = tokio::time::timeout(
        Duration::from_secs(5),
        client.connect(server.addr(), TEST_ALPN),
    )
    .await??;
    let tracked =
        wait_for_tracked_connection(&server.auth, client_id, Duration::from_secs(5)).await;

    assert_eq!(
        server.auth.disconnect_peer(&client_id),
        0,
        "open mode must close nothing on revocation"
    );

    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(
        conn.close_reason().is_none() && tracked.close_reason().is_none(),
        "the revoked peer's connection must stay up in open mode"
    );
    assert!(
        !server.auth.live_connections(&client_id).is_empty(),
        "the live connection must stay tracked"
    );

    conn.close(VarInt::from_u32(0), b"test done");
    client.close().await;
    server.shutdown().await
}

/// Revoking a peer in strict mode closes its tracked connections.
/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-022]
#[tokio::test]
async fn strict_mode_revocation_closes_the_live_connection() -> anyhow::Result<()> {
    let auth = AuthHook::with_managed_alpns(&[TEST_ALPN]);
    let server = TestServer::start(auth).await?;
    let client = make_client().await?;
    let client_id = client.id();
    server.auth.allow(client_id);

    let conn = tokio::time::timeout(
        Duration::from_secs(5),
        client.connect(server.addr(), TEST_ALPN),
    )
    .await??;
    let tracked =
        wait_for_tracked_connection(&server.auth, client_id, Duration::from_secs(5)).await;

    assert!(
        server.auth.disconnect_peer(&client_id) >= 1,
        "strict mode must close the tracked connections"
    );
    assert!(
        wait_for_close(&conn, Duration::from_secs(5)).await,
        "the peer must observe the close in strict mode"
    );
    assert!(
        tracked.close_reason().is_some(),
        "the registry handle must see the close"
    );
    assert!(server.auth.live_connections(&client_id).is_empty());

    client.close().await;
    server.shutdown().await
}

/// Departed ephemeral peers in Open mode must not remain in the connection
/// registry map once a subsequent connection arrives or their entry is polled.
/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-022]
#[tokio::test]
async fn departed_peers_are_pruned_from_the_connection_registry() -> anyhow::Result<()> {
    let auth = AuthHook::with_mode_and_managed_alpns(AuthMode::Open, &[TEST_ALPN]);
    let server = TestServer::start(auth).await?;

    // Connect and completely tear down several ephemeral peers that never
    // reconnect and are never queried via `live_connections`.
    for _ in 0..4 {
        let ephemeral = make_client().await?;
        let ephemeral_id = ephemeral.id();
        let conn = tokio::time::timeout(
            Duration::from_secs(5),
            ephemeral.connect(server.addr(), TEST_ALPN),
        )
        .await??;
        let tracked =
            wait_for_tracked_connection(&server.auth, ephemeral_id, Duration::from_secs(5)).await;
        conn.close(VarInt::from_u32(0), b"ephemeral done");
        drop(conn);
        ephemeral.close().await;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tracked.close_reason().is_none() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "server did not observe ephemeral close"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        drop(tracked);
    }

    // Wait briefly so the endpoint driver drops its strong `Connection` Arcs
    // for the 4 departed ephemeral peers, then connect one long-lived peer:
    // its `after_handshake` -> `track_connection` must sweep the 4 dead entries.
    tokio::time::sleep(Duration::from_millis(250)).await;

    let active = make_client().await?;
    let active_id = active.id();
    let active_conn = tokio::time::timeout(
        Duration::from_secs(5),
        active.connect(server.addr(), TEST_ALPN),
    )
    .await??;
    let active_tracked =
        wait_for_tracked_connection(&server.auth, active_id, Duration::from_secs(5)).await;

    assert_eq!(
        server.auth.tracked_connection_peers(),
        1,
        "departed ephemeral peers must be swept from the connection registry instead of accumulating"
    );

    active_conn.close(VarInt::from_u32(0), b"active done");
    drop(active_conn);
    active.close().await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while active_tracked.close_reason().is_none() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "server did not observe active close"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    drop(active_tracked);

    // Wait for `live_connections(&active_id)` to observe the dead weak handle
    // and remove the empty map entry as well.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !server.auth.live_connections(&active_id).is_empty() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "active connection handle did not drop"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        server.auth.tracked_connection_peers(),
        0,
        "polling live_connections on a peer with no remaining handles must drop its map entry"
    );

    server.shutdown().await
}
