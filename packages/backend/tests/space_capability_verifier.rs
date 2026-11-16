//! Integration tests for [`StoreCapabilityVerifier`] and `AuthHook` coverage of
//! `/kinhive/space/0` (`SPACE_ALPN`).
//!
//! Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, SecretKey};
use kinhive_backend::auth::{AuthHook, AuthMode};
use kinhive_backend::event_emitter::{emit_strict, peer_event};
use kinhive_backend::peer_reducer::PeerEvent;
use kinhive_backend::services::space_capability_verifier::StoreCapabilityVerifier;
use kinhive_backend::ticket_store::SqliteTicketStore;
use kinhive_protocol::{
    BoundedBytes, Capability, CapabilityError, CapabilityVerifier, SPACE_ALPN, SpaceCapability,
    SpaceId,
};
use tempfile::tempdir;

fn fixed_clock() -> u64 {
    1_700_000_000
}

fn peer_key(seed: u8) -> iroh::PublicKey {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[derive(Debug, Clone)]
struct NoopSpaceHandler;

impl ProtocolHandler for NoopSpaceHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        conn.closed().await;
        Ok(())
    }
}

/// Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]
#[tokio::test]
async fn store_capability_verifier_enforces_space_peer_kind_expiry_and_revocation() -> Result<()> {
    let dir = tempdir()?;
    let store = Arc::new(SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?);
    let verifier = StoreCapabilityVerifier::with_clock(Arc::clone(&store), fixed_clock);

    let space_a = SpaceId::from_bytes([0x11; 32]);
    let space_b = SpaceId::from_bytes([0x22; 32]);
    let alice = peer_key(1);
    let bob = peer_key(2);
    let alice_id = alice.to_string();

    emit_strict(
        &store,
        &[peer_event(
            &alice_id,
            PeerEvent::GrantCreated {
                node_id: alice_id.clone(),
                share_id: space_a.to_string(),
                capability: "read".to_string(),
                entitlement_id: None,
            },
        )],
    )
    .await?;

    let valid_read = Capability::new(
        space_a,
        *alice.as_bytes(),
        SpaceCapability::Read,
        [0x01; 32],
        Some(1_700_003_600),
        BoundedBytes::empty(),
    );

    let verified = verifier
        .verify_for_space(&valid_read, &alice, &space_a, SpaceCapability::Read)
        .await
        .expect("projected read grant must verify");
    assert_eq!(verified.space(), space_a);
    assert_eq!(verified.holder(), alice);
    assert_eq!(verified.kind(), SpaceCapability::Read);

    // Wrong space
    let wrong_space_err = verifier
        .verify_for_space(&valid_read, &alice, &space_b, SpaceCapability::Read)
        .await
        .expect_err("wrong SpaceId must be rejected");
    assert_eq!(
        wrong_space_err,
        CapabilityError::WrongSpace {
            expected: space_b,
            actual: space_a,
        }
    );

    // Wrong peer
    let wrong_peer_err = verifier
        .verify_for_space(&valid_read, &bob, &space_a, SpaceCapability::Read)
        .await
        .expect_err("mismatched TLS peer must be rejected");
    assert_eq!(wrong_peer_err, CapabilityError::WrongPeer);

    // Insufficient capability against projected Read grant
    let claimed_write = Capability::new(
        space_a,
        *alice.as_bytes(),
        SpaceCapability::Write,
        [0x02; 32],
        Some(1_700_003_600),
        BoundedBytes::empty(),
    );
    let insufficient_err = verifier
        .verify_for_space(&claimed_write, &alice, &space_a, SpaceCapability::Write)
        .await
        .expect_err("Read grant must not authorize Write capability");
    assert_eq!(
        insufficient_err,
        CapabilityError::InsufficientCapability {
            required: SpaceCapability::Write,
            actual: SpaceCapability::Read,
        }
    );

    // Expired capability
    let expired = Capability::new(
        space_a,
        *alice.as_bytes(),
        SpaceCapability::Read,
        [0x03; 32],
        Some(1_700_000_000),
        BoundedBytes::empty(),
    );
    let expired_err = verifier
        .verify_for_space(&expired, &alice, &space_a, SpaceCapability::Read)
        .await
        .expect_err("expired capability must fail closed");
    assert_eq!(
        expired_err,
        CapabilityError::Expired {
            expires_at_unix_secs: 1_700_000_000,
            now_unix_secs: 1_700_000_000,
        }
    );

    // Revoking the grant immediately invalidates subsequent verifications
    emit_strict(
        &store,
        &[peer_event(
            &alice_id,
            PeerEvent::GrantRevoked {
                node_id: alice_id.clone(),
                share_id: space_a.to_string(),
            },
        )],
    )
    .await?;

    let revoked_err = verifier
        .verify_for_space(&valid_read, &alice, &space_a, SpaceCapability::Read)
        .await
        .expect_err("revoked grant must fail verification");
    assert_eq!(revoked_err, CapabilityError::Revoked);

    Ok(())
}

/// Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]
#[tokio::test]
async fn strict_auth_hook_manages_space_alpn() -> Result<()> {
    let auth = AuthHook::with_mode(AuthMode::Strict);
    let server_ep = Endpoint::builder(iroh::endpoint::presets::Minimal)
        .hooks(auth.clone())
        .bind()
        .await?;
    let mut server_addr = iroh::EndpointAddr::new(server_ep.id());
    for socket in server_ep.bound_sockets() {
        let ip = match socket.ip() {
            std::net::IpAddr::V4(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
            }
            std::net::IpAddr::V6(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
            }
            ip => ip,
        };
        server_addr = server_addr.with_ip_addr(std::net::SocketAddr::new(ip, socket.port()));
    }
    let router = Router::builder(server_ep)
        .accept(SPACE_ALPN, NoopSpaceHandler)
        .spawn();

    let unknown_ep = Endpoint::builder(iroh::endpoint::presets::Minimal)
        .bind()
        .await?;
    match unknown_ep.connect(server_addr.clone(), SPACE_ALPN).await {
        Err(_) => {}
        Ok(conn) => {
            let _ = tokio::time::timeout(Duration::from_secs(3), conn.closed())
                .await
                .expect("strict AuthHook must reject non-whitelisted peer on SPACE_ALPN");
        }
    }

    auth.allow(unknown_ep.id());
    let allowed_conn = unknown_ep.connect(server_addr, SPACE_ALPN).await?;
    assert!(allowed_conn.close_reason().is_none());
    allowed_conn.close(iroh::endpoint::VarInt::from_u32(0), b"done");

    router.shutdown().await?;
    Ok(())
}
