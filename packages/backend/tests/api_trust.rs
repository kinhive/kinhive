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

/// Spec: specs/authorization.md § "Trust Grant Lifecycle"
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
                    "canAnnounceTo": false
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
        assert_eq!(grants_arr[0]["canAnnounceTo"], false);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust Grant Lifecycle"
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
                    "canSyncFrom": false,
                    "canAnnounceTo": false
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
                    "canAnnounceTo": true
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
        assert_eq!(grants_arr[0]["canAnnounceTo"], true);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust Grant Lifecycle"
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
                    "canSyncFrom": false,
                    "canAnnounceTo": false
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

/// Spec: specs/authorization.md § "Trust Grant Lifecycle"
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

/// Spec: specs/authorization.md § "Trust Grant Lifecycle"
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

/// Spec: specs/authorization.md § "Trust Grant Lifecycle"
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
