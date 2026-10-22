//! Node identity endpoint tests.

mod common;

use axum::body::Body;
use common::support::{json_body, with_app};
use http::{Request, StatusCode};
use tower::ServiceExt;

// ── GET /api/nodeInfo ─────────────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Peer Identity via TLS"
#[tokio::test]
async fn node_info_returns_200_with_node_id() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/nodeInfo")
                    .body(Body::empty())?,
            )
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert!(json["nodeId"].is_string(), "nodeId should be a string");
        assert!(
            !json["nodeId"].as_str().unwrap().is_empty(),
            "nodeId should be non-empty"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn node_info_includes_whitelisted_peers_count() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/nodeInfo")
                    .body(Body::empty())?,
            )
            .await?;

        let json = json_body(resp).await?;
        assert_eq!(
            json["whitelistedPeers"], 0,
            "fresh node should have 0 whitelisted peers"
        );
        assert_eq!(
            json["activeWatchers"], 0,
            "fresh node should have 0 active watchers"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Identity via TLS"
#[tokio::test]
async fn node_info_node_addr_has_expected_shape() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/nodeInfo")
                    .body(Body::empty())?,
            )
            .await?;

        let json = json_body(resp).await?;
        let addr = &json["nodeAddr"];
        assert!(addr["nodeId"].is_string());
        assert!(
            addr["addresses"].is_array(),
            "nodeAddr.addresses should be an array"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Identity via TLS"
#[tokio::test]
async fn node_info_node_id_has_valid_format() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/nodeInfo")
                    .body(Body::empty())?,
            )
            .await?;

        let json = json_body(resp).await?;
        let node_id = json["nodeId"].as_str().unwrap();

        assert_eq!(
            node_id.len(),
            64,
            "nodeId should be 64 hex characters (Ed25519 public key)"
        );
        assert!(
            node_id.chars().all(|c| c.is_ascii_hexdigit()),
            "nodeId should be valid hex"
        );

        let addr_node_id = json["nodeAddr"]["nodeId"].as_str().unwrap();
        assert_eq!(
            addr_node_id, node_id,
            "nodeId should be consistent across response"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Identity via TLS"
#[tokio::test]
async fn node_info_addresses_are_valid_sockets() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/nodeInfo")
                    .body(Body::empty())?,
            )
            .await?;

        let json = json_body(resp).await?;
        let addresses = json["nodeAddr"]["addresses"]
            .as_array()
            .expect("addresses must be an array");

        assert!(
            !addresses.is_empty(),
            "node should have at least one address"
        );

        for addr in addresses {
            let addr_str = addr.as_str().expect("each address should be a string");
            let parsed: Result<std::net::SocketAddr, _> = addr_str.parse();
            assert!(
                parsed.is_ok(),
                "address '{}' should be valid socket address format",
                addr_str
            );
        }

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Identity via TLS"
#[tokio::test]
async fn node_info_is_consistent_across_calls() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp1 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/nodeInfo")
                    .body(Body::empty())?,
            )
            .await?;
        let json1 = json_body(resp1).await?;

        let resp2 = app
            .oneshot(
                Request::builder()
                    .uri("/api/nodeInfo")
                    .body(Body::empty())?,
            )
            .await?;
        let json2 = json_body(resp2).await?;

        assert_eq!(
            json1["nodeId"], json2["nodeId"],
            "nodeId should be consistent across calls"
        );

        let addrs1 = json1["nodeAddr"]["addresses"].as_array().unwrap();
        let addrs2 = json2["nodeAddr"]["addresses"].as_array().unwrap();
        assert_eq!(
            addrs1.len(),
            addrs2.len(),
            "address count should be consistent"
        );

        Ok(())
    })
    .await
}
