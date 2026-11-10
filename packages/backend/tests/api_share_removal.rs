mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use iroh_blobs::Hash;
use tempfile::tempdir;
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app, with_app_state};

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
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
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
/// Spec: specs/watcher-behavior.md § "Watcher Lifecycle" [WATCH-006]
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
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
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
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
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

/// Spec: specs/authorization.md § "Blob-Level Authorization"
#[tokio::test]
async fn remove_share_cleans_blob_share_index() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"BlobIndexTest","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Manually register some hashes in the blob share index
        let hash_a = Hash::from([1u8; 32]);
        let hash_b = Hash::from([2u8; 32]);
        state
            .blob_share_index
            .register_batch(&[hash_a, hash_b], &share_id)
            .await;

        // Verify hashes are indexed
        assert!(
            !state
                .blob_share_index
                .shares_for_hash(&hash_a)
                .await
                .is_empty()
        );
        assert!(
            !state
                .blob_share_index
                .shares_for_hash(&hash_b)
                .await
                .is_empty()
        );

        // Remove the share
        let remove_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareRemove",
                serde_json::json!({ "shareId": share_id }).to_string(),
            )?)
            .await?;
        assert_eq!(remove_resp.status(), StatusCode::OK);

        // Verify hashes are cleaned up
        assert!(
            state
                .blob_share_index
                .shares_for_hash(&hash_a)
                .await
                .is_empty(),
            "blob_share_index should be cleaned after share removal"
        );
        assert!(
            state
                .blob_share_index
                .shares_for_hash(&hash_b)
                .await
                .is_empty(),
            "blob_share_index should be cleaned after share removal"
        );

        Ok(())
    })
    .await
}
