mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app_state};
use kinhive_backend::sync::{CompatEntry, NameMappingReason};

/// The per-share compatibility list exposes every alias and every entry that
/// could not be materialized, with the display form of the alias name (the
/// reserved marker stripped) and the story's reason codes.
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-011)
#[tokio::test]
async fn share_compat_lists_aliases_and_not_materialized_entries() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Compat Test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        state
            .mirror_state
            .upsert_name_map(
                &share_id,
                &CompatEntry {
                    wire_path: b"a.txt".to_vec(),
                    local_path: Some("a\u{F000} (case conflict 1).txt".as_bytes().to_vec()),
                    reason: NameMappingReason::CaseCollision,
                },
            )
            .await?;
        state
            .mirror_state
            .upsert_name_map(
                &share_id,
                &CompatEntry {
                    wire_path: b"link/x".to_vec(),
                    local_path: None,
                    reason: NameMappingReason::ContainmentRefused,
                },
            )
            .await?;

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/shares/{share_id}/compat"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let entries = json_body(resp).await?;
        let arr = entries.as_array().expect("array");
        assert_eq!(arr.len(), 2);

        assert_eq!(arr[0]["wirePath"], "a.txt");
        assert_eq!(arr[0]["localPath"], "a (case conflict 1).txt");
        assert_eq!(arr[0]["reason"], "CaseCollision");
        assert_eq!(arr[0]["notMaterialized"], false);

        assert_eq!(arr[1]["wirePath"], "link/x");
        assert!(arr[1]["localPath"].is_null());
        assert_eq!(arr[1]["reason"], "ContainmentRefused");
        assert_eq!(arr[1]["notMaterialized"], true);

        Ok(())
    })
    .await
}
