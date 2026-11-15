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

// ── POST /api/peers/label ────────────────────────────────────────────────────

/// Join `joiner_app` to a freshly created share on `owner_app` and return the
/// share id, so a label test has a real peer with a real grant to name.
async fn join_fresh_share(
    owner_app: &axum::Router,
    joiner_app: &axum::Router,
    name: &str,
) -> anyhow::Result<String> {
    let create_resp = owner_app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            format!(r#"{{"name":"{name}","rootPath":null}}"#),
        )?)
        .await?;
    let created = json_body(create_resp).await?;
    let share_id = created["id"].as_str().unwrap().to_owned();

    let invite_resp = owner_app
        .clone()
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

    Ok(share_id)
}

/// The single peer `GET /api/peers` reports on the joiner.
async fn only_peer_id(app: &axum::Router) -> anyhow::Result<String> {
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/api/peers").body(Body::empty())?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let peers = json_body(resp).await?;
    let items = peers.as_array().expect("peers should be an array");
    assert_eq!(items.len(), 1, "expected exactly one known peer");
    Ok(items[0]["peerId"].as_str().unwrap().to_owned())
}

async fn peer_row(app: &axum::Router, peer_id: &str) -> anyhow::Result<serde_json::Value> {
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/api/peers").body(Body::empty())?)
        .await?;
    let peers = json_body(resp).await?;
    Ok(peers
        .as_array()
        .expect("peers should be an array")
        .iter()
        .find(|row| row["peerId"] == peer_id)
        .cloned()
        .expect("peer row should be listed"))
}

/// Spec: specs/authorization.md § "Peer Labels" [PEERLABEL-001] [PEERLABEL-002] [PEERLABEL-003]
#[tokio::test]
async fn peer_label_round_trips_through_both_listings() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let share_id = join_fresh_share(&owner_app, &joiner_app, "Label Round Trip").await?;
            let peer_id = only_peer_id(&joiner_app).await?;

            let label_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": "  Laptop Ani  " }).to_string(),
                )?)
                .await?;
            assert_eq!(label_resp.status(), StatusCode::OK);
            let labelled = json_body(label_resp).await?;
            assert_eq!(labelled["peerId"], peer_id);
            assert_eq!(
                labelled["displayName"], "Laptop Ani",
                "the stored label is the trimmed one"
            );

            let row = peer_row(&joiner_app, &peer_id).await?;
            assert_eq!(row["displayName"], "Laptop Ani");

            let share_peers_resp = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_id))
                        .body(Body::empty())?,
                )
                .await?;
            assert_eq!(share_peers_resp.status(), StatusCode::OK);
            let share_peers = json_body(share_peers_resp).await?;
            let share_rows = share_peers.as_array().expect("share peers array");
            assert_eq!(share_rows.len(), 1);
            assert_eq!(share_rows[0]["displayName"], "Laptop Ani");

            Ok(())
        })
        .await
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Labels" [PEERLABEL-001] [PEERLABEL-002]
#[tokio::test]
async fn peer_label_clear_removes_the_field() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let share_id = join_fresh_share(&owner_app, &joiner_app, "Label Clear").await?;
            let peer_id = only_peer_id(&joiner_app).await?;

            let set_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": "Laptop Ani" }).to_string(),
                )?)
                .await?;
            assert_eq!(set_resp.status(), StatusCode::OK);

            let clear_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": null }).to_string(),
                )?)
                .await?;
            assert_eq!(clear_resp.status(), StatusCode::OK);
            let cleared = json_body(clear_resp).await?;
            assert!(
                cleared.get("displayName").is_none(),
                "a cleared label is absent from the response, got {cleared}"
            );

            let row = peer_row(&joiner_app, &peer_id).await?;
            assert!(
                row.get("displayName").is_none(),
                "a cleared label is absent from GET /api/peers, got {row}"
            );

            let share_peers_resp = joiner_app
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_id))
                        .body(Body::empty())?,
                )
                .await?;
            let share_peers = json_body(share_peers_resp).await?;
            let share_rows = share_peers.as_array().expect("share peers array");
            assert_eq!(share_rows.len(), 1);
            assert!(
                share_rows[0].get("displayName").is_none(),
                "a cleared label is absent from GET /api/sharePeers, got {}",
                share_rows[0]
            );

            Ok(())
        })
        .await
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Labels" [PEERLABEL-001]
#[tokio::test]
async fn peer_label_rejects_an_overlong_or_control_character_label() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            join_fresh_share(&owner_app, &joiner_app, "Label Validation").await?;
            let peer_id = only_peer_id(&joiner_app).await?;

            let set_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": "Laptop Ani" }).to_string(),
                )?)
                .await?;
            assert_eq!(set_resp.status(), StatusCode::OK);

            // 65 characters: one past the bound, and the bound is counted in
            // characters so a multi-byte name is not cut short.
            let overlong = "a".repeat(65);
            let overlong_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": overlong }).to_string(),
                )?)
                .await?;
            assert_eq!(overlong_resp.status(), StatusCode::BAD_REQUEST);

            let control_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": "Lap\ttop" }).to_string(),
                )?)
                .await?;
            assert_eq!(control_resp.status(), StatusCode::BAD_REQUEST);

            let blank_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": "   " }).to_string(),
                )?)
                .await?;
            assert_eq!(blank_resp.status(), StatusCode::BAD_REQUEST);

            let row = peer_row(&joiner_app, &peer_id).await?;
            assert_eq!(
                row["displayName"], "Laptop Ani",
                "a refused request leaves the stored label unchanged"
            );

            // 64 characters is the largest accepted value.
            let max_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": "b".repeat(64) }).to_string(),
                )?)
                .await?;
            assert_eq!(max_resp.status(), StatusCode::OK);

            let invalid_peer_resp = joiner_app
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": "not-a-peer-id", "label": "x" }).to_string(),
                )?)
                .await?;
            assert_eq!(invalid_peer_resp.status(), StatusCode::BAD_REQUEST);

            Ok(())
        })
        .await
    })
    .await
}

/// Spec: specs/authorization.md § "Peer Labels" [PEERLABEL-004]
#[tokio::test]
async fn peer_label_outlives_the_grant_and_returns_after_a_regrant() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let share_id = join_fresh_share(&owner_app, &joiner_app, "Label Regrant").await?;
            let peer_id = only_peer_id(&joiner_app).await?;

            let set_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/label",
                    serde_json::json!({ "peerId": peer_id, "label": "Laptop Ani" }).to_string(),
                )?)
                .await?;
            assert_eq!(set_resp.status(), StatusCode::OK);

            let revoke_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/revokeShare",
                    serde_json::json!({ "peerId": peer_id, "shareId": share_id }).to_string(),
                )?)
                .await?;
            assert_eq!(revoke_resp.status(), StatusCode::OK);
            assert_eq!(json_body(revoke_resp).await?["revoked"], true);

            let peers_resp = joiner_app
                .clone()
                .oneshot(Request::builder().uri("/api/peers").body(Body::empty())?)
                .await?;
            let peers = json_body(peers_resp).await?;
            assert!(
                peers.as_array().expect("peers array").is_empty(),
                "a device with no grant is not listed, got {peers}"
            );

            // A second share for the same device re-creates the grant; the
            // name must come back without being entered again.
            join_fresh_share(&owner_app, &joiner_app, "Label Regrant Two").await?;

            let row = peer_row(&joiner_app, &peer_id).await?;
            assert_eq!(
                row["displayName"], "Laptop Ani",
                "the label survives the grant that created the device"
            );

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
