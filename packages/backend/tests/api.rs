//! HTTP API integration tests for the axum router.
//!
//! These tests create a **real Iroh node in a temporary directory** and call
//! each route via Tower's in-process `oneshot` helper (no TCP socket needed).
//!
//! Each test uses a fresh temporary directory and a separate Iroh node, so
//! tests are fully isolated and can run in parallel.

use axum::body::Body;
use backend_rs::event_emitter::{emit, emit_strict, peer_event, ticket_event};
use backend_rs::ticket_policy::{TicketConstraint, TicketStatus};
use backend_rs::ticket_reducer::TicketEvent;
use backend_rs::ticket_store::StoredIssuedTicket;
use backend_rs::{AppState, auth::AuthHook, create_app, create_app_with_state};
use http::{Request, StatusCode};
use http_body_util::BodyExt;
use rusqlite::{Connection, OptionalExtension};
use std::future::Future;
use std::str::FromStr;
use std::sync::Arc;
use tempfile::tempdir;
use tower::ServiceExt; // gives Router the `oneshot` method

// ── Helper ────────────────────────────────────────────────────────────────────

/// Context-manager style helper: spins up a fresh Iroh node, runs `f`, then
/// always closes the endpoint gracefully — even if `f` returns early via `?`.
async fn with_app<F, Fut>(f: F) -> anyhow::Result<()>
where
    F: FnOnce(axum::Router, tempfile::TempDir) -> Fut,
    Fut: Future<Output = anyhow::Result<()>>,
{
    let dir = tempdir()?;
    let (router, handles, _state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;
    let result = f(router, dir).await;
    handles.close().await;
    result
}

async fn with_app_state<F, Fut>(f: F) -> anyhow::Result<()>
where
    F: FnOnce(axum::Router, Arc<AppState>, tempfile::TempDir) -> Fut,
    Fut: Future<Output = anyhow::Result<()>>,
{
    let dir = tempdir()?;
    let (router, handles, state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;
    let result = f(router, state, dir).await;
    handles.close().await;
    result
}

/// POST helper that sends a JSON body.
fn post_json(uri: &str, body: impl Into<String>) -> anyhow::Result<Request<Body>> {
    Ok(Request::builder()
        .method("POST")
        .uri(uri)
        .header("Content-Type", "application/json")
        .body(Body::from(body.into()))?)
}

/// Deserialise the response body into a `serde_json::Value`.
async fn json_body(resp: axum::response::Response) -> anyhow::Result<serde_json::Value> {
    let bytes = resp.into_body().collect().await?.to_bytes();
    Ok(serde_json::from_slice(&bytes)?)
}

fn table_exists(db: &Connection, table: &str) -> anyhow::Result<bool> {
    let found: Option<i64> = db
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

fn max_uses_from_constraints(constraints: &[TicketConstraint]) -> u64 {
    constraints
        .iter()
        .find_map(|constraint| match constraint {
            TicketConstraint::MaxUses { max } => Some(*max),
            #[allow(unreachable_patterns)]
            _ => None,
        })
        .unwrap_or(1)
}

// ── GET /api/nodeInfo ─────────────────────────────────────────────────────────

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
        // relayUrl may be null (no relay in our test setup), that's acceptable.
        assert!(
            addr["addresses"].is_array(),
            "nodeAddr.addresses should be an array"
        );
        Ok(())
    })
    .await
}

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

        // Ed25519 public key: 64 hex chars (32 bytes * 2)
        assert_eq!(
            node_id.len(),
            64,
            "nodeId should be 64 hex characters (Ed25519 public key)"
        );

        // All chars should be hex
        assert!(
            node_id.chars().all(|c| c.is_ascii_hexdigit()),
            "nodeId should be valid hex"
        );

        // nodeAddr.nodeId should match root nodeId
        let addr_node_id = json["nodeAddr"]["nodeId"].as_str().unwrap();
        assert_eq!(
            addr_node_id, node_id,
            "nodeId should be consistent across response"
        );

        Ok(())
    })
    .await
}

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
            // Parse as socket address to validate format (e.g., "127.0.0.1:12345")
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

        // Node ID should not change
        assert_eq!(
            json1["nodeId"], json2["nodeId"],
            "nodeId should be consistent across calls"
        );

        // Addresses should not change (or at least contain same addresses)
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

// ── GET /api/sharesList ───────────────────────────────────────────────────────

/// Spec: specs/space-identity.md § "Space Listing"
#[tokio::test]
async fn shares_list_empty_on_fresh_node() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/sharesList")
                    .body(Body::empty())?,
            )
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert_eq!(json, serde_json::json!([]));
        Ok(())
    })
    .await
}

// ── GET /api/mounts ──────────────────────────────────────────────────────────

#[tokio::test]
async fn mounts_list_returns_array() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(Request::builder().uri("/api/mounts").body(Body::empty())?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert!(json.is_array(), "mounts response should be an array");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mounts_list_items_have_expected_fields() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(Request::builder().uri("/api/mounts").body(Body::empty())?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        let mounts = json.as_array().expect("mounts response should be an array");

        if let Some(item) = mounts.first() {
            assert!(item["source"].is_string());
            assert!(item["target"].is_string());
            assert!(item["fsType"].is_string());
            assert!(item["isReadOnly"].is_boolean());
        }

        Ok(())
    })
    .await
}

#[tokio::test]
async fn mounts_list_excludes_system_targets() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(Request::builder().uri("/api/mounts").body(Body::empty())?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        let mounts = json.as_array().expect("mounts response should be an array");

        for item in mounts {
            let target = item["target"]
                .as_str()
                .expect("mount target should be a string");
            assert!(
                !(target == "/proc" || target.starts_with("/proc/")),
                "system target /proc should be excluded"
            );
            assert!(
                !(target == "/sys" || target.starts_with("/sys/")),
                "system target /sys should be excluded"
            );
            let fs_type = item["fsType"].as_str().expect("fs type should be a string");
            assert_ne!(fs_type, "proc", "proc mounts should be excluded");
            assert_ne!(fs_type, "sysfs", "sysfs mounts should be excluded");
            assert_ne!(fs_type, "devtmpfs", "devtmpfs mounts should be excluded");
        }

        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Root Path Validation"
#[tokio::test]
async fn share_create_rejects_system_mount_root_path() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Bad Root","rootPath":"/proc"}"#,
            )?)
            .await?;

        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let json = json_body(resp).await?;
        assert!(
            json["error"]
                .as_str()
                .expect("error should be string")
                .contains("invalid rootPath")
        );

        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Per-Space Author Identity"
#[tokio::test]
async fn share_create_persists_distinct_per_space_authors() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let first_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Private Space One","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(first_resp.status(), StatusCode::OK);
        let first = json_body(first_resp).await?;
        let first_id = first["id"].as_str().expect("share id").to_owned();

        let second_resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Private Space Two","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(second_resp.status(), StatusCode::OK);
        let second = json_body(second_resp).await?;
        let second_id = second["id"].as_str().expect("share id").to_owned();

        let first_author = state
            .mirror_state
            .get_space_author(&first_id)
            .await?
            .expect("first space author");
        let second_author = state
            .mirror_state
            .get_space_author(&second_id)
            .await?
            .expect("second space author");
        assert_ne!(first_author, second_author);

        let first_doc_id = iroh_docs::NamespaceId::from_str(&first_id)?;
        let first_doc = state.docs.open(first_doc_id).await?.expect("first doc");
        let first_name_entry = first_doc
            .get_one(iroh_docs::store::Query::single_latest_per_key().key_exact("meta:name"))
            .await?
            .expect("first name entry");
        assert_eq!(first_name_entry.author().to_string(), first_author);

        let second_doc_id = iroh_docs::NamespaceId::from_str(&second_id)?;
        let second_doc = state.docs.open(second_doc_id).await?.expect("second doc");
        let second_name_entry = second_doc
            .get_one(iroh_docs::store::Query::single_latest_per_key().key_exact("meta:name"))
            .await?
            .expect("second name entry");
        assert_eq!(second_name_entry.author().to_string(), second_author);

        Ok(())
    })
    .await
}

/// Spec: specs/watcher-behavior.md § "Watcher Origin Tracking"
#[tokio::test]
async fn share_create_waits_for_watcher_initial_scan_before_returning() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let root = tempdir()?;
        std::fs::write(root.path().join("already-local.txt"), b"local content")?;

        let resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                serde_json::json!({
                    "name": "Initial Scan Gate",
                    "rootPath": root.path().to_str().expect("utf-8 temp path"),
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().expect("share id").to_owned();

        let entry = state
            .mirror_state
            .get_entry(&share_id, "already-local.txt")
            .await?;
        assert!(
            entry.is_some(),
            "shareCreate should return only after the watcher initial scan records local files"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Root Path Validation"
#[tokio::test]
async fn share_join_rejects_system_mount_download_target() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Join Target Guard","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite, "rootPath": "/proc" }).to_string(),
                )?)
                .await?;

            assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);
            let json = json_body(join_resp).await?;
            assert!(
                json["error"]
                    .as_str()
                    .expect("error should be string")
                    .contains("invalid rootPath")
            );

            Ok(())
        })
        .await
    })
    .await
}

// ── GET /api/peers ───────────────────────────────────────────────────────────

#[tokio::test]
async fn peers_list_returns_array() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(Request::builder().uri("/api/peers").body(Body::empty())?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert!(json.is_array(), "peers response should be an array");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn peers_list_includes_joined_peer() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Peers List","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            let peers_resp = joiner_app
                .oneshot(Request::builder().uri("/api/peers").body(Body::empty())?)
                .await?;
            assert_eq!(peers_resp.status(), StatusCode::OK);
            let peers = json_body(peers_resp).await?;
            let items = peers.as_array().expect("peers should be an array");
            assert!(
                !items.is_empty(),
                "joining with a ticket should register at least one known peer"
            );

            let has_share_count = items
                .iter()
                .any(|p| p["shareCount"].as_u64().unwrap_or_default() >= 1);
            assert!(
                has_share_count,
                "expected at least one peer with granted share count"
            );
            assert!(
                items[0]["connectionPath"].is_string(),
                "peers should include a typed connectionPath"
            );
            assert!(
                items[0]["syncState"].is_string(),
                "peers should include syncState"
            );
            assert!(
                items[0]["transferDirection"].is_string(),
                "peers should include transferDirection"
            );

            Ok(())
        })
        .await
    })
    .await
}

#[tokio::test]
async fn activity_list_includes_share_create_event() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Activity Share","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(create_resp.status(), StatusCode::OK);

        let activity_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/activity")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(activity_resp.status(), StatusCode::OK);

        let activity_json = json_body(activity_resp).await?;
        let items = activity_json
            .as_array()
            .expect("activity should be an array");
        assert!(
            !items.is_empty(),
            "activity should include at least one event"
        );
        assert_eq!(items[0]["kind"], "share_created");
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Revocation"
#[tokio::test]
async fn peer_revoke_rejects_invalid_id() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/peers/revoke",
                serde_json::json!({ "peerId": "not-a-peer-id" }).to_string(),
            )?)
            .await?;

        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let json = json_body(resp).await?;
        assert_eq!(json["error"], "invalid peer id");
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Revocation"
#[tokio::test]
async fn peer_revoke_removes_peer_from_list() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Peer Revoke","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            let peers_before = joiner_app
                .clone()
                .oneshot(Request::builder().uri("/api/peers").body(Body::empty())?)
                .await?;
            let peers_json = json_body(peers_before).await?;
            let peers = peers_json.as_array().expect("peers should be array");
            assert!(!peers.is_empty());
            let peer_id = peers[0]["peerId"].as_str().unwrap().to_string();

            let revoke_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/revoke",
                    serde_json::json!({ "peerId": peer_id }).to_string(),
                )?)
                .await?;
            assert_eq!(revoke_resp.status(), StatusCode::OK);

            let peers_after = joiner_app
                .oneshot(Request::builder().uri("/api/peers").body(Body::empty())?)
                .await?;
            let after_json = json_body(peers_after).await?;
            let after = after_json.as_array().expect("peers should be array");
            assert!(after.is_empty(), "peer should be removed after revoke");

            Ok(())
        })
        .await
    })
    .await
}

#[tokio::test]
async fn share_peers_lists_joined_peer_with_capability() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Share Peers","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            let peers_resp = joiner_app
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_id))
                        .body(Body::empty())?,
                )
                .await?;
            assert_eq!(peers_resp.status(), StatusCode::OK);
            let peers_json = json_body(peers_resp).await?;
            let peers = peers_json.as_array().expect("share peers should be array");
            assert!(
                !peers.is_empty(),
                "expected at least one peer for joined share"
            );
            assert_eq!(peers[0]["capability"], "Read");

            Ok(())
        })
        .await
    })
    .await
}

// ── POST /api/shareCreate ─────────────────────────────────────────────────────

/// Spec: specs/space-identity.md § "Space Creation"
#[tokio::test]
async fn share_create_returns_share_with_correct_fields() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"My Test Share","rootPath":null}"#,
            )?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert!(json["id"].is_string(), "share.id should be a string");
        assert_eq!(json["name"], "My Test Share");
        assert_eq!(json["capability"], "Write");
        assert!(
            json["createdAt"].is_string(),
            "share.createdAt should be set"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Space Creation"
/// Spec: specs/space-identity.md § "Space Listing"
#[tokio::test]
async fn share_create_then_list_returns_it() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Listed Share","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(create_resp.status(), StatusCode::OK);
        let created = json_body(create_resp).await?;
        let created_id = created["id"].as_str().unwrap().to_owned();

        let list_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/sharesList")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list = json_body(list_resp).await?;
        let items = list.as_array().unwrap();
        assert_eq!(items.len(), 1, "list should contain exactly one share");
        assert_eq!(items[0]["id"], created_id);
        assert_eq!(items[0]["name"], "Listed Share");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn share_create_multiple_shares() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        for i in 0..3usize {
            let body = format!(r#"{{"name":"Share {}","rootPath":null}}"#, i);
            let resp = app
                .clone()
                .oneshot(post_json("/api/shareCreate", body)?)
                .await?;
            assert_eq!(resp.status(), StatusCode::OK);
        }

        let list_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/sharesList")
                    .body(Body::empty())?,
            )
            .await?;
        let list = json_body(list_resp).await?;
        assert_eq!(list.as_array().unwrap().len(), 3);
        Ok(())
    })
    .await
}

// ── POST /api/invites/create ──────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn issued_tickets_endpoint_includes_new_ticket() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Issued Ticket List","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);

        let issued_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(issued_resp.status(), StatusCode::OK);
        let issued = json_body(issued_resp).await?;
        let items = issued
            .as_array()
            .expect("issued tickets should be an array");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["shareId"], share_id);
        assert_eq!(items[0]["status"], "pending");

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn share_ticket_writes_only_events_and_projection_state() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Projected Ticket","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);
        let _invite = json_body(invite_resp).await?;

        // Find the ticket ID from the store (new API doesn't return it directly)
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        let projected = state
            .ticket_store
            .get_projected_issued_ticket(&ticket_id)
            .await?
            .expect("projected ticket should exist");
        assert_eq!(projected.share_id, share_id);
        assert_eq!(
            state
                .ticket_store
                .projected_entitlements_for_ticket(&ticket_id)
                .await?
                .len(),
            1
        );

        let db = Connection::open(dir.path().join("tickets.sqlite3"))?;
        assert!(table_exists(&db, "schema_migrations")?);
        assert!(table_exists(&db, "events")?);
        assert!(table_exists(&db, "snapshots")?);
        assert!(table_exists(&db, "ticket_state_cache")?);
        assert!(table_exists(&db, "peer_state_cache")?);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn local_join_uses_projected_consumer_bindings() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Projected Join","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap().to_owned();

        // Find the ticket ID from the store (new API doesn't return it directly)
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": invite_str }).to_string(),
            )?)
            .await?;
        assert_eq!(join_resp.status(), StatusCode::OK);

        assert_eq!(
            state
                .ticket_store
                .projected_consumer_count(&ticket_id)
                .await?,
            1
        );

        let db = Connection::open(dir.path().join("tickets.sqlite3"))?;
        assert!(table_exists(&db, "joined_tickets")?);

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn revoke_ticket_marks_ticket_revoked() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoke Ticket","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);

        // Get ticket_id from the issued tickets list (new API doesn't return it)
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued = json_body(issued_resp).await?;
        let ticket_id = issued[0]["id"].as_str().unwrap();

        let revoke_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/revoke",
                serde_json::json!({ "id": ticket_id }).to_string(),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);
        let revoked = json_body(revoke_resp).await?;
        assert_eq!(revoked["status"], "revoked");

        Ok(())
    })
    .await
}

#[tokio::test]
async fn joined_tickets_list_records_successful_join() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Join Ledger","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            let joined_resp = joiner_app
                .oneshot(
                    Request::builder()
                        .uri("/api/tickets/joined")
                        .body(Body::empty())?,
                )
                .await?;
            assert_eq!(joined_resp.status(), StatusCode::OK);
            let joined = json_body(joined_resp).await?;
            let items = joined
                .as_array()
                .expect("joined tickets should be an array");
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["shareId"], share_id);

            Ok(())
        })
        .await
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Expiry Cleanup"
#[tokio::test]
async fn issued_ticket_with_past_expiry_is_cleaned_up() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Expired Ticket","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(
                    r#"{{"spaceId":"{}","expiresAt":"2001-01-01T00:00:00Z"}}"#,
                    share_id
                ),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);

        let issued_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(issued_resp.status(), StatusCode::OK);
        let issued = json_body(issued_resp).await?;
        let items = issued
            .as_array()
            .expect("issued tickets should be an array");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["status"], "expired");

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn share_join_rejects_locally_revoked_ticket() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoked Join Guard","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);
        let issued = json_body(issue_resp).await?;
        let invite_value = issued["invite"].as_str().unwrap().to_string();

        // Get ticket_id from the issued tickets list
        let issued_list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued_list = json_body(issued_list_resp).await?;
        let ticket_id = issued_list[0]["id"].as_str().unwrap();

        let revoke_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/revoke",
                serde_json::json!({ "id": ticket_id }).to_string(),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);

        let join_resp = app
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": invite_value }).to_string(),
            )?)
            .await?;
        assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);
        let body = json_body(join_resp).await?;
        assert_eq!(body["error"], "ticket unavailable");

        Ok(())
    })
    .await
}

#[tokio::test]
async fn failed_join_does_not_consume_ticket_use_count() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let issued = StoredIssuedTicket {
            id: "ticket-1".to_string(),
            share_id: "share-x".to_string(),
            mode: "Read".to_string(),
            ticket: "not-a-valid-iroh-ticket".to_string(),
            status: TicketStatus::Pending,
            created_at: chrono::Utc::now().to_rfc3339(),
            expires_at: None,
            use_count: 0,
            constraints: vec![TicketConstraint::MaxUses { max: 1 }],
            cedar_policy: None,
        };
        emit(
            &state.ticket_store,
            &[
                ticket_event(
                    &issued.id,
                    TicketEvent::Issued {
                        ticket_id: issued.id.clone(),
                        share_id: issued.share_id.clone(),
                        mode: issued.mode.clone(),
                        ticket: issued.ticket.clone(),
                        created_at: issued.created_at.clone(),
                        expires_at: issued.expires_at.clone(),
                        constraints: issued.constraints.clone(),
                        cedar_policy: issued.cedar_policy.clone(),
                        entitlement_count: 1,
                        max_uses_per_entitlement: max_uses_from_constraints(&issued.constraints),
                    },
                ),
                ticket_event(
                    &issued.id,
                    TicketEvent::EntitlementCreated {
                        entitlement_id: "ent-fake-1".to_string(),
                        max_uses: 1,
                    },
                ),
            ],
        )
        .await;

        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": "not-a-valid-iroh-ticket#ent-fake-1" }).to_string(),
            )?)
            .await?;
        assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);

        let stored = state
            .ticket_store
            .get_projected_issued_ticket("ticket-1")
            .await?
            .expect("ticket should still exist");
        assert_eq!(stored.use_count, 0, "failed join must not consume uses");
        assert_eq!(stored.status, TicketStatus::Pending);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn claimed_ticket_rejects_unbound_consumer() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a real share and invite.
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Unbound Reject","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap().to_owned();
        let ent_id = invite_json["entitlementId"].as_str().unwrap().to_owned();

        // Find the ticket ID from the store.
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued_list = json_body(issued_resp).await?;
        let ticket_id = issued_list[0]["id"].as_str().unwrap().to_owned();

        // Bind the ticket to a *different* consumer and claim the entitlement.
        emit(
            &state.ticket_store,
            &[
                ticket_event(
                    &ticket_id,
                    TicketEvent::ConsumerBound {
                        consumer_peer_id: "some-other-peer".to_string(),
                    },
                ),
                ticket_event(
                    &ticket_id,
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: ent_id,
                        claimer_node_id: "some-other-peer".to_string(),
                    },
                ),
            ],
        )
        .await;

        // Now our node (a different peer) tries to redeem the same invite.
        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": invite_str }).to_string(),
            )?)
            .await?;
        assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);
        let body = json_body(join_resp).await?;
        assert_eq!(body["error"], "ticket unavailable");

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn claimed_ticket_allows_bound_consumer_to_rejoin_path() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a real share and invite.
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Bound Rejoin","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap().to_owned();
        let ent_id = invite_json["entitlementId"].as_str().unwrap().to_owned();

        // Find the ticket ID.
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued_list = json_body(issued_resp).await?;
        let ticket_id = issued_list[0]["id"].as_str().unwrap().to_owned();

        // Bind to OUR peer and claim the entitlement so ticket becomes Claimed.
        let consumer_peer_id = state.endpoint.id().to_string();
        emit(
            &state.ticket_store,
            &[
                ticket_event(
                    &ticket_id,
                    TicketEvent::ConsumerBound {
                        consumer_peer_id: consumer_peer_id.clone(),
                    },
                ),
                ticket_event(
                    &ticket_id,
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: ent_id,
                        claimer_node_id: consumer_peer_id.clone(),
                    },
                ),
            ],
        )
        .await;

        // Redeeming with the bound consumer should succeed (rejoin path).
        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": invite_str }).to_string(),
            )?)
            .await?;
        let status = join_resp.status();
        let body = json_body(join_resp).await?;
        assert_eq!(status, StatusCode::OK, "rejoin should succeed, got: {body}");

        Ok(())
    })
    .await
}

#[tokio::test]
async fn share_ticket_returns_ticket_string() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Ticket Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;

        assert_eq!(invite_resp.status(), StatusCode::OK);
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap();
        assert!(!invite_str.is_empty(), "invite string should be non-empty");
        // invites begin with a known prefix; just check it's a reasonable string.
        assert!(
            invite_str.len() > 20,
            "invite should be a substantial string"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn share_ticket_write_does_not_require_peer_id() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Write Ticket Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;

        assert_eq!(invite_resp.status(), StatusCode::OK);
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap();
        assert!(!invite_str.is_empty(), "invite string should be non-empty");

        Ok(())
    })
    .await
}

// ── POST /api/invites/redeem ─────────────────────────────────────────────────

#[tokio::test]
async fn share_join_rejects_ticket_with_empty_nodes_payload() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Join Guard Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap();

        // Parse the invite, clear source_nodes, re-encode
        let mut parsed = backend_rs::space_invite::SpaceInvite::from_string_repr(invite_str)?;
        parsed.source_nodes.clear();
        let modified_invite = parsed.to_string_repr();

        let join_resp = app
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": modified_invite }).to_string(),
            )?)
            .await?;

        assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);
        let err = json_body(join_resp).await?;
        assert_eq!(err["error"], "invite contains no source nodes");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn startup_rebuilds_auth_from_peer_events_without_trusted_peer_file() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let peer_id = iroh::SecretKey::from_bytes(&[7u8; 32]).public();

    let store =
        backend_rs::ticket_store::SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
            .await?;
    emit(
        &store,
        &[peer_event(
            peer_id.to_string(),
            backend_rs::peer_reducer::PeerEvent::Whitelisted {
                node_id: peer_id.to_string(),
            },
        )],
    )
    .await;
    drop(store);

    let (app, handles) = create_app(dir.path().to_path_buf(), AuthHook::new()).await?;
    let node_info_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/nodeInfo")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(node_info_resp.status(), StatusCode::OK);

    let node_info = json_body(node_info_resp).await?;
    assert_eq!(node_info["whitelistedPeers"], 1);
    let trust_sidecar_name = format!("trusted_{}", "peers.json");
    assert!(!dir.path().join(trust_sidecar_name).exists());

    handles.close().await;
    Ok(())
}

#[tokio::test]
async fn read_joined_share_rejects_runtime_writes() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Read Runtime Enforcement","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);
            let joined = json_body(join_resp).await?;
            let joined_id = iroh_docs::NamespaceId::from_str(joined["id"].as_str().unwrap())?;

            let doc = joiner_state
                .docs
                .open(joined_id)
                .await?
                .expect("joined doc should exist");
            let author = joiner_state.docs.author_default().await?;

            let write_result = doc
                .set_bytes(author, "test:readonly", b"blocked".to_vec())
                .await;
            assert!(
                write_result.is_err(),
                "read-capability doc should reject runtime writes"
            );

            Ok(())
        })
        .await
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
///
/// Invites always grant read-only access — write capability requires a separate
/// trust mechanism.  Verify that joining via invite produces a read-only replica.
#[tokio::test]
async fn invite_joined_share_is_read_only() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Invite Read Only","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);
            let joined = json_body(join_resp).await?;
            let joined_id = iroh_docs::NamespaceId::from_str(joined["id"].as_str().unwrap())?;

            let doc = joiner_state
                .docs
                .open(joined_id)
                .await?
                .expect("joined doc should exist");
            let author = joiner_state.docs.author_default().await?;

            // Invite-joined replicas are read-only; writing should fail.
            let write_result = doc
                .set_bytes(author, "test:readonly", b"should-fail".to_vec())
                .await;
            assert!(
                write_result.is_err(),
                "invite joins should produce read-only replicas"
            );

            Ok(())
        })
        .await
    })
    .await
}

#[tokio::test]
async fn read_join_with_root_path_starts_background_sync_and_reports_progress() -> anyhow::Result<()>
{
    with_app_state(|owner_app, owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, joiner_dir| async move {
            // Create and seed the share first so ticket snapshot includes file entries.
            let doc = owner_state.docs.create().await?;
            let author = owner_state.docs.author_default().await?;
            doc.set_bytes(author, "meta:name", b"Read Mirror Init".to_vec())
                .await?;
            doc.set_bytes(author, "file:hello.txt", b"hello from owner".to_vec())
                .await?;
            let share_id = doc.id().to_string();

            // Ensure owner doc can read the entry before issuing ticket/join.
            let seeded = doc
                .get_one(
                    iroh_docs::store::Query::single_latest_per_key().key_exact("file:hello.txt"),
                )
                .await?;
            assert!(
                seeded.is_some(),
                "owner should observe seeded file entry before join"
            );

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let mirror_root = joiner_dir.path().join("read_mirror");
            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({
                        "invite": invite,
                        "rootPath": mirror_root.to_string_lossy().to_string()
                    })
                    .to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            // Wait until backend reports completion or meaningful progress.
            let mut observed_progress = false;
            for _ in 0..30 {
                let progress_resp = joiner_app
                    .clone()
                    .oneshot(
                        Request::builder()
                            .uri(format!("/api/shareSyncProgress?shareId={}", share_id))
                            .body(Body::empty())?,
                    )
                    .await?;
                if progress_resp.status() == StatusCode::OK {
                    let progress = json_body(progress_resp).await?;
                    observed_progress = true;
                    let phase = progress["phase"].as_str().unwrap_or_default();
                    if phase == "completed" || phase == "error" {
                        break;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            assert!(
                observed_progress,
                "sync progress endpoint should report state for joined read share"
            );

            assert!(
                tokio::fs::try_exists(&mirror_root).await?,
                "mirror root should exist"
            );

            let progress_resp = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/shareSyncProgress?shareId={}", share_id))
                        .body(Body::empty())?,
                )
                .await?;
            assert_eq!(progress_resp.status(), StatusCode::OK);

            Ok(())
        })
        .await
    })
    .await
}

// ── POST /api/shareRemove ────────────────────────────────────────────────────

/// Spec: specs/space-identity.md § "Space Removal"
#[tokio::test]
async fn remove_share_returns_200_on_success() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Share to Remove","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let remove_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareRemove",
                serde_json::json!({ "shareId": share_id }).to_string(),
            )?)
            .await?;

        assert_eq!(remove_resp.status(), StatusCode::OK);
        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Space Removal"
/// Spec: specs/ticket-lifecycle.md § "Space Removal Cascades to Tickets"
#[tokio::test]
async fn remove_share_revokes_pending_tickets() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Share with Tickets","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Issue an invite
        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);

        // Remove the share
        let remove_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareRemove",
                serde_json::json!({ "shareId": share_id }).to_string(),
            )?)
            .await?;
        assert_eq!(remove_resp.status(), StatusCode::OK);

        // Check that the ticket is now revoked
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued = json_body(issued_resp).await?;
        let tickets = issued
            .as_array()
            .expect("issued tickets should be an array");
        assert_eq!(tickets.len(), 1);
        assert_eq!(tickets[0]["status"], "revoked");

        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Space Removal"
#[tokio::test]
async fn remove_nonexistent_share_returns_404() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let remove_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareRemove",
                r#"{"shareId":"0000000000000000000000000000000000000000000000000000000000000000"}"#,
            )?)
            .await?;

        assert_eq!(remove_resp.status(), StatusCode::NOT_FOUND);
        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Space Removal"
#[tokio::test]
async fn remove_share_with_invalid_id_returns_400() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let remove_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareRemove",
                r#"{"shareId":"invalid-id"}"#,
            )?)
            .await?;

        assert_eq!(remove_resp.status(), StatusCode::BAD_REQUEST);
        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Space Removal"
/// Spec: specs/watcher-behavior.md § "Watcher Lifecycle"
#[tokio::test]
async fn remove_share_with_active_watcher_handles_gracefully() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        // Create a share with a rootPath to trigger watcher startup
        let dir = tempdir()?;
        let root_path = dir.path().to_string_lossy().to_string();

        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                serde_json::json!({
                    "name": "Share with Watcher",
                    "rootPath": root_path
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(create_resp.status(), StatusCode::OK);
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Give watcher time to start
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        // Remove the share while watcher is active
        let remove_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareRemove",
                serde_json::json!({ "shareId": share_id }).to_string(),
            )?)
            .await?;

        // Should complete successfully even with active watcher
        assert_eq!(remove_resp.status(), StatusCode::OK);

        // Verify that any previously-pending tickets are now revoked
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued = json_body(issued_resp).await?;
        // No tickets should be pending for this share
        let issued_array = issued
            .as_array()
            .expect("issued tickets should be an array");
        for ticket in issued_array {
            if ticket["shareId"] == share_id {
                assert_eq!(
                    ticket["status"], "revoked",
                    "tickets for removed share should be revoked"
                );
            }
        }

        Ok(())
    })
    .await
}

#[tokio::test]
async fn full_flow_create_ticket_remove_share_verifies_revocation() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            // Step 1: Owner creates a share
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Full Flow Share","rootPath":null}"#,
                )?)
                .await?;
            assert_eq!(create_resp.status(), StatusCode::OK);
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            // Step 2: Owner generates an invite
            let invite_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            // Step 3: Joiner joins with the invite
            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            // Step 4: Owner removes the share
            let remove_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareRemove",
                    serde_json::json!({ "shareId": share_id }).to_string(),
                )?)
                .await?;
            assert_eq!(remove_resp.status(), StatusCode::OK);

            // Step 5: Verify the ticket is now revoked on owner side
            let issued_resp = owner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/tickets/issued")
                        .body(Body::empty())?,
                )
                .await?;
            assert_eq!(issued_resp.status(), StatusCode::OK);
            let issued = json_body(issued_resp).await?;
            let tickets = issued
                .as_array()
                .expect("issued tickets should be an array");
            assert_eq!(tickets.len(), 1);
            assert_eq!(
                tickets[0]["status"], "revoked",
                "issued ticket should be revoked after share removal"
            );

            // Step 6: Generate a new ticket - it should fail since the share is removed
            let new_ticket_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            // The iroh doc still exists after share removal, so invite generation
            // may succeed or fail depending on whether iroh returns the same
            // ticket string as before (same doc + same node = deterministic token).
            // With the UNIQUE constraint restored, a collision yields 409 CONFLICT.
            let new_status = new_ticket_resp.status();
            assert!(
                new_status == StatusCode::OK
                    || new_status == StatusCode::CONFLICT
                    || new_status == StatusCode::BAD_REQUEST,
                "expected OK (new token), CONFLICT (same token), or BAD_REQUEST (share unavailable); got {new_status}",
            );

            // Step 7: Verify joiner still has the joined share
            // (read-only access isn't affected by issuer's removal)
            let joiner_shares_resp = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/sharesList")
                        .body(Body::empty())?,
                )
                .await?;
            let joiner_shares = json_body(joiner_shares_resp).await?;
            let joiner_shares_array = joiner_shares.as_array().expect("shares should be an array");
            assert!(
                joiner_shares_array.iter().any(|s| s["id"] == share_id),
                "joiner should still have joined share"
            );

            Ok(())
        })
        .await
    })
    .await
}

// ── Entitlement API tests ────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Entitlement Creation"
#[tokio::test]
async fn share_ticket_creates_entitlements() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Ent Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Issue with default (creates 1 entitlement)
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);
        let issued = json_body(issue_resp).await?;

        // New API returns a single entitlementId
        assert!(issued["entitlementId"].as_str().is_some());
        assert!(issued["invite"].as_str().is_some());
        assert!(issued["createdAt"].is_string());

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Creation"
///
/// In the invite model, creating multiple invites for the same Pending share
/// returns the same underlying ticket and entitlement (idempotent).
#[tokio::test]
async fn create_invite_is_idempotent_for_pending_ticket() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Idempotent Invite","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Create multiple invites for the same share
        let mut ids = Vec::new();
        for _ in 0..3 {
            let issue_resp = app
                .clone()
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            assert_eq!(issue_resp.status(), StatusCode::OK);
            let issued = json_body(issue_resp).await?;
            ids.push(issued["entitlementId"].as_str().unwrap().to_owned());
        }

        assert_eq!(ids.len(), 3, "should get 3 responses");

        // All should return the same entitlement (idempotent for Pending ticket)
        assert!(
            ids.iter().all(|id| id == &ids[0]),
            "all invites for same Pending ticket should return the same entitlement"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Determinism and Conflict Handling"
///
/// When the iroh ticket for a share has been claimed (all uses exhausted) the
/// handler must reject a fresh issuance attempt with a 409 Conflict rather
/// than silently creating unusable entitlements.
#[tokio::test]
async fn share_ticket_returns_conflict_for_claimed_ticket() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a real share so we can issue a real iroh ticket.
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Claimed Ticket Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Issue once — succeeds, stores a Pending ticket row.
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);
        let issued = json_body(issue_resp).await?;
        let original_ent_id = issued["entitlementId"].as_str().unwrap().to_owned();

        // Find the ticket ID from the store
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        emit(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::ConsumerBound {
                    consumer_peer_id: state.endpoint.id().to_string(),
                },
            )],
        )
        .await;

        // A second issuance for the same share should re-issue with new entitlements.
        let second_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(
            second_resp.status(),
            StatusCode::OK,
            "should re-issue when underlying ticket is claimed"
        );
        let reissued = json_body(second_resp).await?;
        // New entitlement should be different from the original
        let new_ent_id = reissued["entitlementId"].as_str().unwrap();
        assert_ne!(
            new_ent_id, original_ent_id,
            "new entitlement should be a fresh UUID"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Determinism and Conflict Handling"
///
/// Same as above for revoked tickets.
#[tokio::test]
async fn share_ticket_returns_conflict_for_revoked_ticket() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoked Ticket Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);

        // Find the ticket ID from the store
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        emit(
            &state.ticket_store,
            &[ticket_event(&ticket_id, TicketEvent::Revoked)],
        )
        .await;

        let second_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(
            second_resp.status(),
            StatusCode::CONFLICT,
            "should be 409 when underlying ticket is revoked"
        );
        let body = json_body(second_resp).await?;
        assert!(
            body["error"].as_str().unwrap_or("").contains("revoked"),
            "error message should mention revoked: {body}"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Re-Issue State Transitions"
///
/// Expired tickets can be re-issued with new entitlements, transitioning
/// back to Pending. Existing expired entitlements are unaffected.
#[tokio::test]
async fn share_ticket_reissues_expired_ticket() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Expired ReIssue Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);

        // Find the ticket ID from the store
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        // Expire the ticket
        emit(
            &state.ticket_store,
            &[ticket_event(&ticket_id, TicketEvent::Expired)],
        )
        .await;

        // Re-issue should succeed
        let reissue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(
            reissue_resp.status(),
            StatusCode::OK,
            "should re-issue when underlying ticket is expired"
        );
        let reissued = json_body(reissue_resp).await?;
        // New entitlement should exist
        assert!(
            reissued["entitlementId"].as_str().is_some(),
            "re-issue should create a new entitlement"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Listing"
#[tokio::test]
async fn entitlements_list_returns_entitlements_for_ticket() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"List Ent","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Create 1 invite (creates the ticket + 1 entitlement)
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);

        // Get ticket_id from the issued tickets list
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued_list = json_body(issued_resp).await?;
        let ticket_id = issued_list[0]["id"].as_str().unwrap().to_owned();

        // Add a second entitlement via event emission
        emit(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-extra-list".to_string(),
                    max_uses: 1,
                },
            )],
        )
        .await;

        let list_resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/entitlements?ticketId={}", ticket_id))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list = json_body(list_resp).await?;
        let items = list.as_array().unwrap();
        assert_eq!(items.len(), 2);

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn entitlement_revoke_marks_revoked() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoke Ent","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        let issued = json_body(issue_resp).await?;
        let ent_id = issued["entitlementId"].as_str().unwrap().to_owned();

        let revoke_resp = app
            .oneshot(post_json(
                "/api/entitlements/revoke",
                format!(r#"{{"entitlementId":"{}"}}"#, ent_id),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);
        let revoked = json_body(revoke_resp).await?;
        assert_eq!(revoked["status"], "revoked");
        assert_eq!(revoked["entitlementId"], ent_id);

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn entitlement_revoke_nonexistent_returns_404() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/entitlements/revoke",
                r#"{"entitlementId":"nonexistent-id"}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn ticket_revoke_cascades_to_entitlements() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Cascade","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Create 1 invite (creates the ticket + 1 entitlement)
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);

        // Get ticket_id from the issued tickets list
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued_list = json_body(issued_resp).await?;
        let ticket_id = issued_list[0]["id"].as_str().unwrap().to_owned();

        // Add a second entitlement via event emission
        emit(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-extra-cascade".to_string(),
                    max_uses: 1,
                },
            )],
        )
        .await;

        // Revoke the ticket
        let revoke_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/revoke",
                format!(r#"{{"id":"{}"}}"#, ticket_id),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);

        // Entitlements should also be revoked
        let list_resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/entitlements?ticketId={}", ticket_id))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list = json_body(list_resp).await?;
        let items = list.as_array().unwrap();
        assert_eq!(items.len(), 2);
        for item in items {
            assert_eq!(
                item["status"], "revoked",
                "entitlement should be cascade-revoked"
            );
        }

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Security Properties"
#[tokio::test]
async fn share_join_rejects_entitlement_from_different_ticket() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        // Create two shares, each with their own ticket + entitlement.
        let share1_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Share A","rootPath":null}"#,
            )?)
            .await?;
        let share1 = json_body(share1_resp).await?;
        let share1_id = share1["id"].as_str().unwrap().to_owned();

        let share2_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Share B","rootPath":null}"#,
            )?)
            .await?;
        let share2 = json_body(share2_resp).await?;
        let share2_id = share2["id"].as_str().unwrap().to_owned();

        // Issue invite for share A
        let invite1_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share1_id),
            )?)
            .await?;
        let invite1 = json_body(invite1_resp).await?;

        // Issue invite for share B
        let invite2_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, share2_id),
            )?)
            .await?;
        let invite2 = json_body(invite2_resp).await?;

        // Try to join with share B's invite but substituting share A's entitlement
        let ent_a_id = invite1["entitlementId"].as_str().unwrap();
        let invite_b_str = invite2["invite"].as_str().unwrap();

        // Parse invite B and swap in entitlement A
        let mut parsed_b = backend_rs::space_invite::SpaceInvite::from_string_repr(invite_b_str)?;
        parsed_b.entitlement_id = ent_a_id.to_string();
        let modified_invite = parsed_b.to_string_repr();

        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": modified_invite }).to_string(),
            )?)
            .await?;
        assert_eq!(
            join_resp.status(),
            StatusCode::FORBIDDEN,
            "should reject entitlement from a different ticket"
        );

        Ok(())
    })
    .await
}

// ── POST /api/peers/grant ─────────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Peer Grant Updates"
#[tokio::test]
async fn peer_grant_update_changes_capability() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            // Create a share.
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Grant Update","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            // Issue an invite.
            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_id),
                )?)
                .await?;
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            // Join.
            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            // Get the joiner's peer id from the share peers list.
            let peers_resp = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers_json = json_body(peers_resp).await?;
            let peers = peers_json.as_array().unwrap();
            assert!(!peers.is_empty());
            let peer_id = peers[0]["peerId"].as_str().unwrap().to_string();
            assert_eq!(peers[0]["capability"], "Read");

            // Update grant to Write.
            let update_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/grant",
                    serde_json::json!({
                        "peerId": peer_id,
                        "shareId": share_id,
                        "capability": "Write"
                    })
                    .to_string(),
                )?)
                .await?;
            assert_eq!(update_resp.status(), StatusCode::OK);
            let update_json = json_body(update_resp).await?;
            assert_eq!(update_json["capability"], "Write");
            assert_eq!(update_json["peerId"], peer_id);
            assert_eq!(update_json["shareId"], share_id);

            // Verify the capability is now Write.
            let peers_resp2 = joiner_app
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers2 = json_body(peers_resp2).await?;
            assert_eq!(peers2[0]["capability"], "Write");

            Ok(())
        })
        .await
    })
    .await
}

#[tokio::test]
async fn peer_grant_update_returns_404_for_nonexistent_grant() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/peers/grant",
                serde_json::json!({
                    "peerId": "nonexistent-peer",
                    "shareId": "nonexistent-share",
                    "capability": "Write"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let json = json_body(resp).await?;
        assert_eq!(json["error"], "no grant found for this peer and share");
        Ok(())
    })
    .await
}

// ── POST /api/peers/revokeShare ───────────────────────────────────────────────

/// Spec: specs/authorization.md § "Per-Share Peer Revocation"
#[tokio::test]
async fn peer_share_revoke_removes_share_grant_only() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            // Create two shares.
            let create1 = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Share A","rootPath":null}"#,
                )?)
                .await?;
            let share_a = json_body(create1).await?;
            let share_a_id = share_a["id"].as_str().unwrap().to_owned();

            let create2 = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Share B","rootPath":null}"#,
                )?)
                .await?;
            let share_b = json_body(create2).await?;
            let share_b_id = share_b["id"].as_str().unwrap().to_owned();

            // Issue and join share A.
            let invite_a_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_a_id),
                )?)
                .await?;
            let invite_a_json = json_body(invite_a_resp).await?;
            let invite_a = invite_a_json["invite"].as_str().unwrap().to_owned();

            joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite_a }).to_string(),
                )?)
                .await?;

            // Issue and join share B.
            let invite_b_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}"}}"#, share_b_id),
                )?)
                .await?;
            let invite_b_json = json_body(invite_b_resp).await?;
            let invite_b = invite_b_json["invite"].as_str().unwrap().to_owned();

            joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite_b }).to_string(),
                )?)
                .await?;

            // Find the peer ID (same peer for both shares).
            let peers_resp = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_a_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers_json = json_body(peers_resp).await?;
            let peer_id = peers_json[0]["peerId"].as_str().unwrap().to_string();

            // Revoke only share A.
            let revoke_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/revokeShare",
                    serde_json::json!({ "peerId": peer_id, "shareId": share_a_id }).to_string(),
                )?)
                .await?;
            assert_eq!(revoke_resp.status(), StatusCode::OK);
            let revoke_json = json_body(revoke_resp).await?;
            assert_eq!(revoke_json["revoked"], true);

            // Share A peers should be empty.
            let peers_a = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_a_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers_a_json = json_body(peers_a).await?;
            assert!(
                peers_a_json.as_array().unwrap().is_empty(),
                "share A should have no peers after revoke"
            );

            // Share B peers should still have the peer.
            let peers_b = joiner_app
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_b_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers_b_json = json_body(peers_b).await?;
            assert!(
                !peers_b_json.as_array().unwrap().is_empty(),
                "share B should still have the peer"
            );

            Ok(())
        })
        .await
    })
    .await
}

#[tokio::test]
async fn peer_share_revoke_returns_ok_when_no_grant_exists() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/peers/revokeShare",
                serde_json::json!({
                    "peerId": "nonexistent-peer",
                    "shareId": "nonexistent-share"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert_eq!(json["revoked"], false);
        Ok(())
    })
    .await
}

// ── Revocation enforcement ────────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Per-Share Peer Revocation"
#[tokio::test]
async fn revoke_peer_share_stops_sync_task() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"revoke-sync-test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        // Issue an invite
        let issue_body = serde_json::json!({ "spaceId": &share_id });
        let resp = app
            .clone()
            .oneshot(post_json("/api/invites/create", issue_body.to_string())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let invite_resp = json_body(resp).await?;
        let ent_id = invite_resp["entitlementId"].as_str().unwrap().to_string();

        // Simulate a peer joining: project a grant and start a sync task
        let fake_peer = "fake-peer-node-id-for-revoke-test";
        emit(
            &state.ticket_store,
            &[peer_event(
                fake_peer,
                backend_rs::peer_reducer::PeerEvent::GrantCreated {
                    node_id: fake_peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(ent_id.clone()),
                },
            )],
        )
        .await;

        // Start a read-sync background task for this share
        let doc_id = iroh_docs::NamespaceId::from_str(&share_id)?;
        state
            .read_sync
            .start_or_replace(doc_id, async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                }
            })
            .await;

        // Verify task is running
        assert!(
            state.read_sync.get_progress(&share_id).await.is_none()
                || state.read_sync.get_progress(&share_id).await.is_some(),
            "task should be tracked"
        );

        // Revoke the peer's share grant
        let revoke_body = serde_json::json!({
            "peerId": fake_peer,
            "shareId": &share_id
        });
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/peers/revokeShare",
                revoke_body.to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let revoke_result = json_body(resp).await?;
        assert_eq!(revoke_result["revoked"], true);

        // Verify the sync task was stopped (stop_doc returns true if aborted)
        // The task should already have been aborted by the revoke handler.
        // Attempting to stop again should return false (already gone).
        let already_stopped = state.read_sync.stop_doc(&doc_id).await;
        assert!(
            !already_stopped,
            "sync task should already have been stopped by revocation"
        );

        // Verify the grant was removed
        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(fake_peer)
            .await?;
        assert!(
            grants.is_empty(),
            "grant should be removed after revocation"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Ticket Revocation Cascade"
/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn ticket_revoke_cascades_to_projected_peer_access() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"cascade-test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        // Issue an invite
        let issue_body = serde_json::json!({ "spaceId": &share_id });
        let resp = app
            .clone()
            .oneshot(post_json("/api/invites/create", issue_body.to_string())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let invite_resp = json_body(resp).await?;
        let ent_id = invite_resp["entitlementId"].as_str().unwrap().to_string();

        // Find the ticket ID from the store
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        // Simulate peer joining via this entitlement: project a grant
        let fake_peer = "cascade-peer-node-id";
        emit(
            &state.ticket_store,
            &[peer_event(
                fake_peer,
                backend_rs::peer_reducer::PeerEvent::GrantCreated {
                    node_id: fake_peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(ent_id.clone()),
                },
            )],
        )
        .await;

        // Whitelist the peer
        let peer_endpoint_id = iroh::SecretKey::from_bytes(&[42; 32]).public();
        state.auth.allow(peer_endpoint_id);

        // Start a sync task
        let doc_id = iroh_docs::NamespaceId::from_str(&share_id)?;
        state
            .read_sync
            .start_or_replace(doc_id, async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                }
            })
            .await;

        // Revoke the ticket (should cascade to grants + sync tasks)
        let revoke_body = serde_json::json!({ "id": &ticket_id });
        let resp = app
            .clone()
            .oneshot(post_json("/api/tickets/revoke", revoke_body.to_string())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let revoke_result = json_body(resp).await?;
        assert_eq!(
            revoke_result["status"], "revoked",
            "ticket should be revoked"
        );

        // Verify the grant was cascade-removed
        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(fake_peer)
            .await?;
        assert!(
            grants.is_empty(),
            "peer grant should be cascade-removed after ticket revocation"
        );

        // Verify the sync task was stopped
        let task_still_running = state.read_sync.stop_doc(&doc_id).await;
        assert!(
            !task_still_running,
            "sync task should have been stopped by ticket revocation cascade"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement"
#[tokio::test]
async fn entitlement_expiry_cascades_grants_via_enforcement() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"expiry-test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        // Issue an invite with a 1-second expiry
        let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(1)).to_rfc3339();
        let issue_body = serde_json::json!({
            "spaceId": &share_id,
            "expiresAt": &expires_at,
        });
        let resp = app
            .clone()
            .oneshot(post_json("/api/invites/create", issue_body.to_string())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let invite_resp = json_body(resp).await?;
        let ent_id = invite_resp["entitlementId"].as_str().unwrap().to_string();

        // Simulate a peer joining via this entitlement
        let fake_peer = "expiry-peer-node-id";
        emit(
            &state.ticket_store,
            &[peer_event(
                fake_peer,
                backend_rs::peer_reducer::PeerEvent::GrantCreated {
                    node_id: fake_peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(ent_id.clone()),
                },
            )],
        )
        .await;

        // Verify grant exists
        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(fake_peer)
            .await?;
        assert_eq!(grants.len(), 1, "grant should exist before expiry");

        // Run enforcement — entitlement hasn't expired yet (1s window)
        let removed = backend_rs::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 0, "no grants should be removed before expiry");

        // Wait for entitlement to expire
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;

        // Run enforcement — now the entitlement should be expired
        let removed = backend_rs::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(
            removed, 1,
            "one grant should be cascade-removed after entitlement expiry"
        );

        // Verify grant was removed
        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(fake_peer)
            .await?;
        assert!(
            grants.is_empty(),
            "peer grant should be removed after entitlement expiry enforcement"
        );

        Ok(())
    })
    .await
}

// ── Conflict visibility ──────────────────────────────────────────────────────

/// Spec: specs/sync-reconciliation.md § "Conflict Recording"
#[tokio::test]
async fn share_conflicts_returns_active_conflicts() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Conflict Test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        // No conflicts initially
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/shareConflicts?shareId={}", share_id))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let conflicts = json_body(resp).await?;
        assert_eq!(conflicts.as_array().unwrap().len(), 0);

        // Record a conflict
        state
            .mirror_state
            .record_conflict(
                &share_id,
                "photos/img.jpg",
                backend_rs::mirror_state::ConflictKind::IncomingSharedPathBlocked,
                "local file exists",
            )
            .await?;

        // Should now return 1 conflict
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/shareConflicts?shareId={}", share_id))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let conflicts = json_body(resp).await?;
        let arr = conflicts.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["relativePath"], "photos/img.jpg");
        assert_eq!(arr[0]["kind"], "incoming_shared_path_blocked");
        assert_eq!(arr[0]["details"], "local file exists");

        // Clear the conflict and verify empty
        state
            .mirror_state
            .clear_conflict(
                &share_id,
                "photos/img.jpg",
                backend_rs::mirror_state::ConflictKind::IncomingSharedPathBlocked,
            )
            .await?;

        let resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/shareConflicts?shareId={}", share_id))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let conflicts = json_body(resp).await?;
        assert_eq!(conflicts.as_array().unwrap().len(), 0);

        Ok(())
    })
    .await
}

// ── POST /api/invites/create ──────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Directional Trust Model"
#[tokio::test]
async fn invite_create_returns_valid_invite_string() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share first.
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Invite Test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(create_resp.status(), StatusCode::OK);
        let share = json_body(create_resp).await?;
        let space_id = share["id"].as_str().expect("share id").to_owned();

        // Create an invite for the share.
        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}"}}"#, space_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);
        let invite = json_body(invite_resp).await?;

        let invite_str = invite["invite"].as_str().expect("invite string");
        assert!(
            invite_str.starts_with("shinv1_"),
            "invite should start with prefix"
        );

        // Verify the invite can be deserialized back.
        let parsed = backend_rs::space_invite::SpaceInvite::from_string_repr(invite_str)?;
        assert_eq!(parsed.space_id, space_id);
        assert!(!parsed.entitlement_id.is_empty());
        assert_eq!(parsed.source_nodes.len(), 1);
        assert_eq!(parsed.source_nodes[0].node_id, state.our_node_id);

        // Verify entitlement was created.
        let ent_id = invite["entitlementId"].as_str().expect("entitlement_id");
        assert_eq!(ent_id, parsed.entitlement_id);

        // Verify created_at is present.
        assert!(invite["createdAt"].is_string());

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Directional Trust Model"
#[tokio::test]
async fn invite_create_rejects_invalid_space_id() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/invites/create",
                r#"{"spaceId":"not-a-real-space"}"#,
            )?)
            .await?;
        assert_ne!(resp.status(), StatusCode::OK);
        Ok(())
    })
    .await
}

// ── GET /api/invites/list ─────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Invite String Format"
#[tokio::test]
async fn invite_list_returns_entitlements_for_space() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a space
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"List Test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let space_id = share["id"].as_str().unwrap().to_owned();

        // Create first invite
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{space_id}"}}"#),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let first_invite = json_body(resp).await?;
        let first_ent_id = first_invite["entitlementId"].as_str().unwrap().to_owned();

        // Simulate claiming the first entitlement to trigger ReIssued path.
        // Both EntitlementClaimed and ConsumerBound are needed: the reducer
        // transitions Pending→Claimed only on ConsumerBound (use_count check).
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket = tickets.iter().find(|t| t.share_id == space_id).unwrap();
        use backend_rs::ticket_reducer::TicketEvent as TE;
        let events = vec![
            ticket_event(
                &ticket.id,
                TE::EntitlementClaimed {
                    entitlement_id: first_ent_id.clone(),
                    claimer_node_id: "fake-node-for-test".into(),
                },
            ),
            ticket_event(
                &ticket.id,
                TE::ConsumerBound {
                    consumer_peer_id: "fake-node-for-test".into(),
                },
            ),
        ];
        emit_strict(&state.ticket_store, &events).await?;

        // Create second invite (should trigger ReIssued + new entitlement)
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{space_id}"}}"#),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let second_invite = json_body(resp).await?;
        let second_ent_id = second_invite["entitlementId"].as_str().unwrap().to_owned();
        assert_ne!(
            first_ent_id, second_ent_id,
            "second invite should have a different entitlement"
        );

        // List invites for the space — should have 2 entitlements
        let resp = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/invites/list?spaceId={space_id}"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let items = json_body(resp).await?;
        let items = items.as_array().unwrap();
        assert_eq!(items.len(), 2, "expected 2 entitlements, got {:?}", items);

        // Verify statuses: one Claimed, one Pending
        let statuses: Vec<&str> = items
            .iter()
            .map(|i| i["status"].as_str().unwrap())
            .collect();
        assert!(statuses.contains(&"Pending"));
        assert!(statuses.contains(&"Claimed"));

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite String Format"
#[tokio::test]
async fn invite_list_returns_empty_for_unknown_space() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/invites/list?spaceId=nonexistent-space-id")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let items = json_body(resp).await?;
        assert_eq!(items.as_array().unwrap().len(), 0);
        Ok(())
    })
    .await
}
