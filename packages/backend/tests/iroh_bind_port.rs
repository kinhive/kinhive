//! Integration tests for pinning the Iroh QUIC/UDP bind port (`IROH_BIND_PORT`).
//!
//! Spec: specs/endpoint-runtime.md § "UDP Bind Port Pinning"

use std::net::UdpSocket;

use kinhive_backend::{auth::AuthHook, create_app_with_state};

/// With `IROH_BIND_PORT` set, the Iroh QUIC/UDP sockets must bind exactly that
/// port so the node can sit behind a static port forward and accept direct
/// peer connections.
///
/// Safe env manipulation: cargo-nextest runs one process per test, and this is
/// the only test in this binary that touches `IROH_BIND_PORT`.
/// Spec: specs/endpoint-runtime.md § "UDP Bind Port Pinning" [IROH-001]
#[tokio::test]
async fn pinned_bind_port_is_used_for_quic_sockets() -> anyhow::Result<()> {
    // Reserve a free UDP port, then release it for the endpoint to bind.
    let probe = UdpSocket::bind("0.0.0.0:0")?;
    let port = probe.local_addr()?.port();
    drop(probe);

    let saved = std::env::var("IROH_BIND_PORT").ok();
    unsafe {
        std::env::set_var("IROH_BIND_PORT", port.to_string());
    }

    let dir = tempfile::tempdir()?;
    let result = create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await;

    // Restore the environment before asserting so a failure cannot leak state.
    unsafe {
        match saved {
            Some(value) => std::env::set_var("IROH_BIND_PORT", value),
            None => std::env::remove_var("IROH_BIND_PORT"),
        }
    }

    let (_app, handles, _state) = result?;
    let sockets = handles.endpoint.bound_sockets();
    assert!(
        sockets.iter().any(|addr| addr.port() == port),
        "expected a bound QUIC socket on port {port}, got {sockets:?}"
    );
    handles.close().await;
    Ok(())
}
