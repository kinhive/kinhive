mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app_state};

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

/// Spec: specs/sync-reconciliation.md § "Conflict Recording"
#[tokio::test]
async fn resolve_conflict_clears_it_and_logs_activity() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Resolve Test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        // Record a conflict directly
        state
            .mirror_state
            .record_conflict(
                &share_id,
                "notes/readme.md",
                backend_rs::mirror_state::ConflictKind::IncomingSharedPathBlocked,
                "local file blocks sync",
            )
            .await?;

        // Resolve via API (keep_local strategy)
        let resolve_body = serde_json::json!({
            "shareId": &share_id,
            "relativePath": "notes/readme.md",
            "kind": "incoming_shared_path_blocked",
            "strategy": "keep_local"
        });
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/conflicts/resolve",
                resolve_body.to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let result = json_body(resp).await?;
        assert_eq!(result["resolved"], true);

        // Conflict list should be empty
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/shareConflicts?shareId={}", share_id))
                    .body(Body::empty())?,
            )
            .await?;
        let conflicts = json_body(resp).await?;
        assert_eq!(conflicts.as_array().unwrap().len(), 0);

        // Activity should contain a ConflictResolved event
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/activity")
                    .body(Body::empty())?,
            )
            .await?;
        let activity = json_body(resp).await?;
        let events = activity.as_array().unwrap();
        let conflict_event = events
            .iter()
            .find(|e| e["kind"] == "conflict_resolved")
            .expect("should have a conflict_resolved activity event");
        assert_eq!(conflict_event["shareId"], share_id);
        assert!(
            conflict_event["message"]
                .as_str()
                .unwrap()
                .contains("notes/readme.md"),
            "activity message should reference the file path"
        );

        Ok(())
    })
    .await
}
