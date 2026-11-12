mod common;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use http::{Request, StatusCode};
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app_state};
use kinhive_backend::AppState;
use kinhive_backend::mirror_state::ConflictKind;

/// Seed a share doc with one remote file entry so conflict resolution has
/// remote content to apply.
async fn seed_share_with_remote_file(
    state: &Arc<AppState>,
    relative_path: &str,
    content: &[u8],
) -> anyhow::Result<String> {
    let doc = state.docs.create().await?;
    let author = state.docs.author_default().await?;
    let key = kinhive_backend::doc_keys::file_key(relative_path);
    doc.set_bytes(author, key.into_bytes(), content.to_vec())
        .await?;
    Ok(doc.id().to_string())
}

/// Point the share's read mirror at a fresh directory under the test tempdir.
async fn configure_mirror_root(
    state: &Arc<AppState>,
    dir: &tempfile::TempDir,
    share_id: &str,
) -> anyhow::Result<std::path::PathBuf> {
    let mirror = dir.path().join("mirror");
    tokio::fs::create_dir_all(&mirror).await?;
    state
        .mirror_state
        .upsert_read_mirror_root(share_id, mirror.to_str().unwrap())
        .await?;
    Ok(mirror)
}

async fn list_conflicts(app: &Router, share_id: &str) -> anyhow::Result<serde_json::Value> {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/shareConflicts?shareId={}", share_id))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    json_body(resp).await
}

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
                kinhive_backend::mirror_state::ConflictKind::IncomingSharedPathBlocked,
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
        let created_at = arr[0]["createdAt"].as_str().expect("createdAt present");
        let updated_at = arr[0]["updatedAt"].as_str().expect("updatedAt present");
        assert!(!created_at.is_empty(), "createdAt should not be empty");
        assert!(!updated_at.is_empty(), "updatedAt should not be empty");

        // Clear the conflict and verify empty
        state
            .mirror_state
            .clear_conflict(
                &share_id,
                "photos/img.jpg",
                kinhive_backend::mirror_state::ConflictKind::IncomingSharedPathBlocked,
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
                kinhive_backend::mirror_state::ConflictKind::IncomingSharedPathBlocked,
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

/// Spec: specs/sync-reconciliation.md § "Conflict Recording"
#[tokio::test]
async fn resolve_conflict_keep_remote_replaces_local_file() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let share_id =
            seed_share_with_remote_file(&state, "notes/readme.md", b"remote content").await?;
        let mirror = configure_mirror_root(&state, &dir, &share_id).await?;
        tokio::fs::create_dir_all(mirror.join("notes")).await?;
        tokio::fs::write(mirror.join("notes/readme.md"), b"local content").await?;
        state
            .mirror_state
            .record_conflict(
                &share_id,
                "notes/readme.md",
                ConflictKind::FileSystemApplyError,
                "apply failed",
            )
            .await?;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/conflicts/resolve",
                serde_json::json!({
                    "shareId": &share_id,
                    "relativePath": "notes/readme.md",
                    "kind": "file_system_apply_error",
                    "strategy": "keep_remote"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let result = json_body(resp).await?;
        assert_eq!(result["resolved"], true);

        let written = tokio::fs::read_to_string(mirror.join("notes/readme.md")).await?;
        assert_eq!(written, "remote content");
        let conflicts = list_conflicts(&app, &share_id).await?;
        assert_eq!(conflicts.as_array().unwrap().len(), 0);

        Ok(())
    })
    .await
}

/// Spec: specs/sync-reconciliation.md § "Conflict Recording"
#[tokio::test]
async fn resolve_conflict_keep_both_preserves_local_copy() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let share_id =
            seed_share_with_remote_file(&state, "notes/readme.md", b"remote content").await?;
        let mirror = configure_mirror_root(&state, &dir, &share_id).await?;
        tokio::fs::create_dir_all(mirror.join("notes")).await?;
        tokio::fs::write(mirror.join("notes/readme.md"), b"local content").await?;
        state
            .mirror_state
            .record_conflict(
                &share_id,
                "notes/readme.md",
                ConflictKind::FileSystemApplyError,
                "apply failed",
            )
            .await?;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/conflicts/resolve",
                serde_json::json!({
                    "shareId": &share_id,
                    "relativePath": "notes/readme.md",
                    "kind": "file_system_apply_error",
                    "strategy": "keep_both"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let result = json_body(resp).await?;
        assert_eq!(result["resolved"], true);

        let written = tokio::fs::read_to_string(mirror.join("notes/readme.md")).await?;
        assert_eq!(written, "remote content");
        let preserved = tokio::fs::read_to_string(mirror.join("notes/readme.conflict.md")).await?;
        assert_eq!(preserved, "local content");
        let conflicts = list_conflicts(&app, &share_id).await?;
        assert_eq!(conflicts.as_array().unwrap().len(), 0);

        Ok(())
    })
    .await
}

/// Spec: specs/sync-reconciliation.md § "Conflict Recording"
#[tokio::test]
async fn resolve_conflict_without_remote_entry_returns_bad_request() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let doc = state.docs.create().await?;
        let share_id = doc.id().to_string();
        let _mirror = configure_mirror_root(&state, &dir, &share_id).await?;

        for strategy in ["keep_remote", "keep_both"] {
            state
                .mirror_state
                .record_conflict(
                    &share_id,
                    "missing.md",
                    ConflictKind::FileSystemApplyError,
                    "no remote entry",
                )
                .await?;
            let resp = app
                .clone()
                .oneshot(post_json(
                    "/api/conflicts/resolve",
                    serde_json::json!({
                        "shareId": &share_id,
                        "relativePath": "missing.md",
                        "kind": "file_system_apply_error",
                        "strategy": strategy
                    })
                    .to_string(),
                )?)
                .await?;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // The conflict stays active until a strategy succeeds.
        let conflicts = list_conflicts(&app, &share_id).await?;
        assert_eq!(conflicts.as_array().unwrap().len(), 1);

        Ok(())
    })
    .await
}

/// Spec: specs/sync-reconciliation.md § "Bulk Conflict Resolution" [CONF-001]
#[tokio::test]
async fn resolve_all_conflicts_reports_failed_count() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let share_id = seed_share_with_remote_file(&state, "a.md", b"remote a").await?;
        let mirror = configure_mirror_root(&state, &dir, &share_id).await?;
        tokio::fs::write(mirror.join("a.md"), b"local a").await?;
        for (path, details) in [("a.md", "first"), ("b.md", "second")] {
            state
                .mirror_state
                .record_conflict(&share_id, path, ConflictKind::FileSystemApplyError, details)
                .await?;
        }

        // keep_remote resolves a.md only; b.md has no remote entry.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/conflicts/resolve-all",
                serde_json::json!({ "shareId": &share_id, "strategy": "keep_remote" }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let result = json_body(resp).await?;
        assert_eq!(result["resolvedCount"], 1);
        assert_eq!(result["failedCount"], 1);

        let conflicts = list_conflicts(&app, &share_id).await?;
        let arr = conflicts.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["relativePath"], "b.md");

        // keep_local dismisses the rest.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/conflicts/resolve-all",
                serde_json::json!({ "shareId": &share_id, "strategy": "keep_local" }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let result = json_body(resp).await?;
        assert_eq!(result["resolvedCount"], 1);
        assert_eq!(result["failedCount"], 0);
        assert_eq!(
            list_conflicts(&app, &share_id)
                .await?
                .as_array()
                .unwrap()
                .len(),
            0
        );

        Ok(())
    })
    .await
}

/// `POST /api/conflicts/resolve` with `KeepRemote` must resolve wire paths
/// through `resolve_wire_path` so a child of a collision-aliased directory
/// lands inside the aliased directory without creating a plain wire directory
/// (#426).
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-010]
#[tokio::test]
async fn resolve_conflict_keep_remote_writes_into_aliased_parent_directory() -> anyhow::Result<()> {
    use kinhive_backend::sync::name_map::CompatEntry;
    use kinhive_backend::sync::{FsCapabilities, LocalNamePolicy, NameMappingReason, NameTarget};

    with_app_state(|app, state, dir| async move {
        let share_id =
            seed_share_with_remote_file(&state, "docs/readme.md", b"remote aliased").await?;
        let mirror = configure_mirror_root(&state, &dir, &share_id).await?;

        state.mirror_state.set_local_name_policy(
            &share_id,
            LocalNamePolicy::for_target(
                NameTarget::Posix,
                FsCapabilities {
                    case_insensitive: true,
                    normalization_insensitive: false,
                },
            ),
        );
        let aliased_dir = "docs\u{F000} (case conflict 1)";
        tokio::fs::create_dir_all(mirror.join("DOCS")).await?;
        tokio::fs::create_dir_all(mirror.join(aliased_dir)).await?;
        state
            .mirror_state
            .upsert_name_map(
                &share_id,
                &CompatEntry {
                    wire_path: b"docs".to_vec(),
                    local_path: Some(aliased_dir.as_bytes().to_vec()),
                    reason: NameMappingReason::CaseCollision,
                },
            )
            .await?;

        state
            .mirror_state
            .record_conflict(
                &share_id,
                "docs/readme.md",
                ConflictKind::FileSystemApplyError,
                "apply failed",
            )
            .await?;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/conflicts/resolve",
                serde_json::json!({
                    "shareId": &share_id,
                    "relativePath": "docs/readme.md",
                    "kind": "file_system_apply_error",
                    "strategy": "keep_remote"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let written = tokio::fs::read_to_string(mirror.join(aliased_dir).join("readme.md")).await?;
        assert_eq!(written, "remote aliased");
        assert!(
            !mirror.join("docs").exists(),
            "KeepRemote must not create a plain `docs/` directory beside the collision alias"
        );

        Ok(())
    })
    .await
}
