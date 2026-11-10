mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app_state};

/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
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
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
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
