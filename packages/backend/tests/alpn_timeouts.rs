//! Stream I/O and close-grace timeout enforcement on custom Iroh ALPN handlers.
//!
//! `/kinhive/entitlement-claim/1` and `/kinhive/reshare-write/1` are unmanaged
//! ALPNs accepted by `AuthHook` in both `Open` and `Strict` modes so foreign
//! joiners and downstream writers can present application-level credentials.
//! Each accepted connection spawns a router task, so stream opening, request
//! reading, response writing and post-reply close-grace waiting must all be
//! bounded and close idle connections explicitly.
//!
//! Spec: specs/endpoint-runtime.md § "Custom ALPN Stream Timeouts" [IROH-005]

mod common;

use std::time::Duration;

use common::support::TestNode;
use iroh::{Endpoint, EndpointAddr, RelayMode};
use kinhive_backend::entitlement_claim::{
    ENTITLEMENT_CLAIM_ALPN, EntitlementClaimRequest, EntitlementClaimResponse,
};
use kinhive_backend::protocol::reshare_write::RESHARE_WRITE_ALPN;

fn loopback_addr(endpoint: &Endpoint) -> EndpointAddr {
    let mut addr = EndpointAddr::new(endpoint.id());
    for socket in endpoint.bound_sockets() {
        let ip = match socket.ip() {
            std::net::IpAddr::V4(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
            }
            std::net::IpAddr::V6(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
            }
            ip => ip,
        };
        addr = addr.with_ip_addr(std::net::SocketAddr::new(ip, socket.port()));
    }
    addr
}

async fn make_client() -> anyhow::Result<Endpoint> {
    Ok(Endpoint::builder(iroh::endpoint::presets::N0)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?)
}

/// After replying on `/kinhive/entitlement-claim/1`, the server keeps the
/// connection open only for the short close-grace window (2 s) and then closes
/// it even if the peer holds its `Connection` handle open indefinitely.
///
/// Spec: specs/endpoint-runtime.md § "Custom ALPN Stream Timeouts" [IROH-005]
#[tokio::test(flavor = "multi_thread")]
async fn entitlement_claim_closes_after_grace_when_peer_holds_connection_open() -> anyhow::Result<()>
{
    let server = TestNode::start().await?;
    let client = make_client().await?;
    let conn = client
        .connect(
            loopback_addr(&server.state.endpoint),
            ENTITLEMENT_CLAIM_ALPN,
        )
        .await?;

    let (mut send, mut recv) = conn.open_bi().await?;
    let req = EntitlementClaimRequest {
        ticket: "nonexistent-ticket".into(),
        entitlement_id: "nonexistent-entitlement".into(),
    };
    send.write_all(&serde_json::to_vec(&req)?).await?;
    send.finish()?;

    let resp_bytes = recv.read_to_end(64 * 1024).await?;
    let resp: EntitlementClaimResponse = serde_json::from_slice(&resp_bytes)?;
    assert!(!resp.ok, "unknown entitlement must be denied cleanly");

    // Peer intentionally holds `conn` open without closing; the server must
    // release the connection after its 2 s close-grace window instead of
    // parking the accept task forever on `conn.closed().await`.
    tokio::time::timeout(Duration::from_secs(5), conn.closed())
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "server never closed `/kinhive/entitlement-claim/1` after the close-grace window"
            )
        })?;

    client.close().await;
    server.close().await;
    Ok(())
}

/// An accepted connection on `/kinhive/entitlement-claim/1` that never opens a
/// bi-directional stream is aborted and closed within the stream I/O timeout
/// (10 s) instead of parking the accept task indefinitely.
///
/// Spec: specs/endpoint-runtime.md § "Custom ALPN Stream Timeouts" [IROH-005]
#[tokio::test(flavor = "multi_thread")]
async fn entitlement_claim_aborts_connection_that_never_opens_a_stream() -> anyhow::Result<()> {
    let server = TestNode::start().await?;
    let client = make_client().await?;
    let conn = client
        .connect(
            loopback_addr(&server.state.endpoint),
            ENTITLEMENT_CLAIM_ALPN,
        )
        .await?;

    tokio::time::timeout(Duration::from_secs(13), conn.closed())
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "server never closed an idle `/kinhive/entitlement-claim/1` connection that opened no stream"
            )
        })?;

    client.close().await;
    server.close().await;
    Ok(())
}

/// An accepted connection on `/kinhive/reshare-write/1` that opens a stream and
/// stalls mid-payload without finishing is aborted and closed within the stream
/// I/O timeout (10 s).
///
/// Spec: specs/endpoint-runtime.md § "Custom ALPN Stream Timeouts" [IROH-005]
#[tokio::test(flavor = "multi_thread")]
async fn reshare_write_aborts_stalled_incomplete_request_stream() -> anyhow::Result<()> {
    let server = TestNode::start().await?;
    let client = make_client().await?;
    let conn = client
        .connect(loopback_addr(&server.state.endpoint), RESHARE_WRITE_ALPN)
        .await?;

    let (mut send, _recv) = conn.open_bi().await?;
    send.write_all(b"{\"spaceId\":\"stalled").await?;
    // Deliberately never call `send.finish()`, keeping `send` and `conn` alive.

    tokio::time::timeout(Duration::from_secs(13), conn.closed())
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "server never closed a stalled `/kinhive/reshare-write/1` stream within the I/O timeout"
            )
        })?;

    drop(send);
    client.close().await;
    server.close().await;
    Ok(())
}
