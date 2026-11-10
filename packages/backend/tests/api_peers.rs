mod common;

use std::time::Duration;

use axum::body::Body;
use http::{Request, StatusCode};
use tower::ServiceExt;

use common::support::{json_body, post_json, wait_until, with_app, with_app_state};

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
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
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

// ── GET /api/peers — connection path reporting ───────────────────────────────

/// Spec: specs/endpoint-runtime.md § "Connection Path Reporting" [CONNPATH-001, CONNPATH-002, CONNPATH-003]
#[tokio::test]
async fn peers_list_reports_direct_path_after_join() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Connection Path","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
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

            // Both nodes run on loopback with relay disabled, so the joined
            // peer's real transport is a direct path — the reported path must
            // reflect it instead of `unknown`.
            wait_until(Duration::from_secs(15), Duration::from_millis(250), || {
                let app = joiner_app.clone();
                async move {
                    let resp = app
                        .oneshot(Request::builder().uri("/api/peers").body(Body::empty())?)
                        .await?;
                    let peers = json_body(resp).await?;
                    Ok(peers
                        .as_array()
                        .map(|items| items.iter().any(|p| p["connectionPath"] == "direct"))
                        .unwrap_or(false))
                }
            })
            .await?;

            Ok(())
        })
        .await
    })
    .await
}

// ── GET /api/activity ────────────────────────────────────────────────────────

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

// ── POST /api/peers/revoke ───────────────────────────────────────────────────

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
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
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

// ── GET /api/sharePeers ──────────────────────────────────────────────────────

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
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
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
