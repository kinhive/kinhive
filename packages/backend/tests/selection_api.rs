mod common;

use axum::body::Body;
use http::{Request, StatusCode, header};
use tower::ServiceExt;

use common::support::{json_body, with_app_state};
use kinhive_backend::fs::selection::SELECT_FILE_NAME;
use kinhive_backend::mirror_state::PathKind;

/// Create a Space and give it a mirror root, the way a joined Space has one.
async fn share_with_mirror(
    app: &axum::Router,
    state: &kinhive_backend::AppState,
    root: &std::path::Path,
) -> anyhow::Result<String> {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/shareCreate")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"name":"Selection Test","rootPath":null}"#))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let share = json_body(resp).await?;
    let share_id = share["id"].as_str().unwrap().to_string();

    std::fs::create_dir_all(root)?;
    state
        .mirror_state
        .upsert_read_mirror_root(&share_id, &root.to_string_lossy())
        .await?;
    Ok(share_id)
}

fn put_selection(share_id: &str, body: String) -> anyhow::Result<Request<Body>> {
    Ok(Request::builder()
        .method("PUT")
        .uri(format!("/api/shares/{share_id}/selection"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))?)
}

/// The selection endpoint answers the stored text, its grammar and one row per
/// rule, and a write replaces the file and reports the plan effect.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-016)
#[tokio::test]
async fn selection_round_trips_through_the_api() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let root = dir.path().join("mirror");
        let share_id = share_with_mirror(&app, &state, &root).await?;
        for path in ["photos/a.jpg", "photos/raw/b.cr3", "notes.txt"] {
            state
                .mirror_state
                .upsert_entry(&share_id, path, PathKind::Available, Some("h"), Some("1"))
                .await?;
        }

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/shares/{share_id}/selection"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["text"], "", "no file yet");
        assert_eq!(
            body["selectedPaths"], 3,
            "a missing file selects every path, so the counts must say so"
        );
        assert_eq!(body["excludedPaths"], 0);
        assert!(body["error"].is_null());

        let text = "+ photos/\n- photos/raw/\n";
        let resp = app
            .clone()
            .oneshot(put_selection(
                &share_id,
                serde_json::json!({ "text": text }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["selection"]["selectedPaths"], 1);
        assert_eq!(body["selection"]["excludedPaths"], 2);
        assert_eq!(body["selection"]["rules"].as_array().unwrap().len(), 2);
        assert_eq!(body["selection"]["rules"][0]["effect"], "include");
        assert_eq!(body["selection"]["rules"][0]["pattern"], "photos/");
        assert_eq!(body["selection"]["rules"][1]["effect"], "exclude");
        assert_eq!(
            body["newlyDeselected"],
            serde_json::json!(["notes.txt", "photos/raw/b.cr3"])
        );
        assert_eq!(body["newlySelected"], serde_json::json!([]));

        let stored = std::fs::read_to_string(root.join(SELECT_FILE_NAME))?;
        assert_eq!(stored, text, "the file is written verbatim");

        // Widening the selection reports newlySelected.
        let widened = "+ photos/\n+ notes.txt\n";
        let resp = app
            .clone()
            .oneshot(put_selection(
                &share_id,
                serde_json::json!({ "text": widened }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(
            body["newlySelected"],
            serde_json::json!(["notes.txt", "photos/raw/b.cr3"])
        );
        assert_eq!(body["newlyDeselected"], serde_json::json!([]));
        Ok(())
    })
    .await
}

/// An empty selection file is an empty inclusion list and selects nothing,
/// while a missing one selects everything: the two states are distinct.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-015, SYNC-016)
#[tokio::test]
async fn an_empty_selection_file_selects_nothing_but_a_missing_one_selects_all()
-> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let root = dir.path().join("mirror");
        let share_id = share_with_mirror(&app, &state, &root).await?;
        for path in ["notes.txt", "photos/a.jpg"] {
            state
                .mirror_state
                .upsert_entry(&share_id, path, PathKind::Available, Some("h"), Some("1"))
                .await?;
        }

        std::fs::write(root.join(SELECT_FILE_NAME), "")?;

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/shares/{share_id}/selection"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["text"], "", "the file exists and is empty");
        assert_eq!(
            body["selectedPaths"], 0,
            "an empty inclusion list selects nothing"
        );
        assert_eq!(body["excludedPaths"], 2);
        assert!(body["error"].is_null());
        Ok(())
    })
    .await
}

/// A text that does not parse is rejected and leaves the file untouched.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-016)
#[tokio::test]
async fn an_invalid_selection_is_rejected_without_writing() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let root = dir.path().join("mirror");
        let share_id = share_with_mirror(&app, &state, &root).await?;

        let good = "+ photos/\n";
        let resp = app
            .clone()
            .oneshot(put_selection(
                &share_id,
                serde_json::json!({ "text": good }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = app
            .clone()
            .oneshot(put_selection(
                &share_id,
                serde_json::json!({ "text": "photos/\n" }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body = json_body(resp).await?;
        assert!(
            body["error"]
                .as_str()
                .unwrap_or_default()
                .contains("line 1"),
            "the rejection names the offending line: {body}"
        );

        let stored = std::fs::read_to_string(root.join(SELECT_FILE_NAME))?;
        assert_eq!(stored, good, "a rejected write changes nothing");
        Ok(())
    })
    .await
}

/// A Space with no mirror root has no selection to read or write.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-016)
#[tokio::test]
async fn a_share_without_a_mirror_root_answers_404() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/shareCreate")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"Owned","rootPath":null}"#))?,
            )
            .await?;
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/shares/{share_id}/selection"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        Ok(())
    })
    .await
}
