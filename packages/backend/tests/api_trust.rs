mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app_state};

fn delete_json(uri: &str, body: impl Into<String>) -> anyhow::Result<Request<Body>> {
    Ok(Request::builder()
        .method("DELETE")
        .uri(uri)
        .header("Content-Type", "application/json")
        .body(Body::from(body.into()))?)
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001] [TRUST-003]
#[tokio::test]
async fn trust_grant_creates_and_lists() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Grant trust to a peer for a space.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["ok"], true);

        // List grants — should contain the new grant.
        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert_eq!(grants_arr.len(), 1);
        assert_eq!(grants_arr[0]["granteeNodeId"], "peer-abc");
        assert_eq!(grants_arr[0]["spaceId"], "space-1");
        assert_eq!(grants_arr[0]["canDiscover"], true);
        assert_eq!(grants_arr[0]["canSyncFrom"], true);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
///
/// A payload written against the retired announce capability still applies:
/// unknown fields are ignored, so an older client keeps working.
#[tokio::test]
async fn trust_grant_ignores_the_retired_announce_field() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-legacy",
                    "spaceId": "space-legacy",
                    "canDiscover": true,
                    "canSyncFrom": true,
                    "canAnnounceTo": true
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let grants = json_body(list_resp).await?;
        let row = &grants.as_array().unwrap()[0];
        assert_eq!(row["granteeNodeId"], "peer-legacy");
        assert_eq!(row["canDiscover"], true);
        assert_eq!(row["canSyncFrom"], true);
        assert!(row.get("canAnnounceTo").is_none());

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
#[tokio::test]
async fn trust_grant_update_changes_caps() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Initial grant.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": false
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        // Update grant — change canSyncFrom.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        // Verify updated caps.
        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert_eq!(grants_arr.len(), 1);
        assert_eq!(grants_arr[0]["canSyncFrom"], true);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-002]
#[tokio::test]
async fn trust_revoke_removes_grant() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Create a grant.
        app.clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": false
                })
                .to_string(),
            )?)
            .await?;

        // Revoke it.
        let resp = app
            .clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["revoked"], true);

        // List grants — should be empty.
        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert!(grants_arr.is_empty());

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-002]
#[tokio::test]
async fn trust_revoke_nonexistent_returns_false() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-does-not-exist",
                    "spaceId": "space-1"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["revoked"], false);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
#[tokio::test]
async fn trust_grant_validation_rejects_empty_fields() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Empty granteeNodeId.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "",
                    "spaceId": "space-1",
                    "canDiscover": true
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Empty spaceId.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "",
                    "canDiscover": true
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001] [TRUST-003]
#[tokio::test]
async fn trust_multiple_spaces_per_peer() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Grant trust for two different spaces to the same peer.
        app.clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true
                })
                .to_string(),
            )?)
            .await?;

        app.clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-2",
                    "canDiscover": true,
                    "canSyncFrom": true
                })
                .to_string(),
            )?)
            .await?;

        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert_eq!(grants_arr.len(), 2);

        // Revoke only space-1.
        app.clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1"
                })
                .to_string(),
            )?)
            .await?;

        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert_eq!(grants_arr.len(), 1);
        assert_eq!(grants_arr[0]["spaceId"], "space-2");

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-004]
#[tokio::test]
async fn discoverable_lists_inbound_can_discover_grants() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let granter = "peer-granter";
        let grantee = state.our_node_id.clone();
        for (space, can_discover) in [("space-in", true), ("space-out", false)] {
            let event = kinhive_backend::domain::event_emitter::trust_event(
                format!("{granter}:{grantee}"),
                kinhive_backend::domain::trust_reducer::TrustEvent::SpaceTrustGranted {
                    granter_node_id: granter.to_string(),
                    grantee_node_id: grantee.clone(),
                    space_id: space.to_string(),
                    capabilities: kinhive_backend::domain::trust_reducer::TrustCaps {
                        can_discover,
                        can_sync_from: true,
                    },
                },
            );
            kinhive_backend::domain::event_emitter::emit_strict(&state.ticket_store, &[event])
                .await
                .expect("emit trust event");
        }

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/discoverable")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let entries = json_body(resp).await?;
        let arr = entries.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["granterNodeId"], granter);
        assert_eq!(arr[0]["spaceId"], "space-in");
        assert_eq!(arr[0]["canSyncFrom"], true);

        Ok(())
    })
    .await
}
