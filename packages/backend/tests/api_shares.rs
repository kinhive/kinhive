mod common;

use axum::body::Body;
use bytes::Bytes;
use http::{Request, StatusCode};
use std::str::FromStr;
use std::time::Duration;
use tempfile::tempdir;
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app, with_app_state};

// ── GET /api/sharesList ───────────────────────────────────────────────────────

/// Spec: specs/space-identity.md § "Space Listing"
#[tokio::test]
async fn shares_list_empty_on_fresh_node() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/sharesList")
                    .body(Body::empty())?,
            )
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert_eq!(json, serde_json::json!([]));
        Ok(())
    })
    .await
}

// ── GET /api/mounts ──────────────────────────────────────────────────────────

#[tokio::test]
async fn mounts_list_returns_array() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(Request::builder().uri("/api/mounts").body(Body::empty())?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert!(json.is_array(), "mounts response should be an array");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mounts_list_items_have_expected_fields() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(Request::builder().uri("/api/mounts").body(Body::empty())?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        let mounts = json.as_array().expect("mounts response should be an array");

        if let Some(item) = mounts.first() {
            assert!(item["source"].is_string());
            assert!(item["target"].is_string());
            assert!(item["fsType"].is_string());
            assert!(item["isReadOnly"].is_boolean());
            assert!(item["isDirectory"].is_boolean());
        }

        Ok(())
    })
    .await
}

/// Spec: specs/api-surface.md § "Mount Listing"
#[tokio::test]
async fn mounts_list_reports_directory_state_from_the_filesystem() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(Request::builder().uri("/api/mounts").body(Body::empty())?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        let mounts = json.as_array().expect("mounts response should be an array");

        for item in mounts {
            let target = item["target"]
                .as_str()
                .expect("mount target should be a string");
            let is_directory = item["isDirectory"]
                .as_bool()
                .expect("isDirectory should be a boolean");
            let expected = std::fs::metadata(target)
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false);

            assert_eq!(
                is_directory, expected,
                "isDirectory for {target} should match the filesystem entry"
            );
        }

        Ok(())
    })
    .await
}

#[tokio::test]
async fn mounts_list_excludes_system_targets() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(Request::builder().uri("/api/mounts").body(Body::empty())?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        let mounts = json.as_array().expect("mounts response should be an array");

        for item in mounts {
            let target = item["target"]
                .as_str()
                .expect("mount target should be a string");
            assert!(
                !(target == "/proc" || target.starts_with("/proc/")),
                "system target /proc should be excluded"
            );
            assert!(
                !(target == "/sys" || target.starts_with("/sys/")),
                "system target /sys should be excluded"
            );
            let fs_type = item["fsType"].as_str().expect("fs type should be a string");
            assert_ne!(fs_type, "proc", "proc mounts should be excluded");
            assert_ne!(fs_type, "sysfs", "sysfs mounts should be excluded");
            assert_ne!(fs_type, "devtmpfs", "devtmpfs mounts should be excluded");
        }

        Ok(())
    })
    .await
}

// ── POST /api/shareCreate ────────────────────────────────────────────────────

/// Spec: specs/space-identity.md § "Root Path Validation"
#[tokio::test]
async fn share_create_rejects_system_mount_root_path() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Bad Root","rootPath":"/proc"}"#,
            )?)
            .await?;

        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let json = json_body(resp).await?;
        assert!(
            json["error"]
                .as_str()
                .expect("error should be string")
                .contains("invalid rootPath")
        );

        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Per-Space Author Identity"
#[tokio::test]
async fn share_create_persists_distinct_per_space_authors() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let first_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Private Space One","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(first_resp.status(), StatusCode::OK);
        let first = json_body(first_resp).await?;
        let first_id = first["id"].as_str().expect("share id").to_owned();

        let second_resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Private Space Two","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(second_resp.status(), StatusCode::OK);
        let second = json_body(second_resp).await?;
        let second_id = second["id"].as_str().expect("share id").to_owned();

        let first_author = state
            .mirror_state
            .get_space_author(&first_id)
            .await?
            .expect("first space author");
        let second_author = state
            .mirror_state
            .get_space_author(&second_id)
            .await?
            .expect("second space author");
        assert_ne!(first_author, second_author);

        let first_doc_id = iroh_docs::NamespaceId::from_str(&first_id)?;
        let first_doc = state.docs.open(first_doc_id).await?.expect("first doc");
        let first_name_entry = first_doc
            .get_one(iroh_docs::store::Query::single_latest_per_key().key_exact("meta:name"))
            .await?
            .expect("first name entry");
        assert_eq!(first_name_entry.author().to_string(), first_author);

        let second_doc_id = iroh_docs::NamespaceId::from_str(&second_id)?;
        let second_doc = state.docs.open(second_doc_id).await?.expect("second doc");
        let second_name_entry = second_doc
            .get_one(iroh_docs::store::Query::single_latest_per_key().key_exact("meta:name"))
            .await?
            .expect("second name entry");
        assert_eq!(second_name_entry.author().to_string(), second_author);

        Ok(())
    })
    .await
}

/// Spec: specs/watcher-behavior.md § "Watcher Origin Tracking" [WATCH-007]
#[tokio::test]
async fn share_create_waits_for_watcher_initial_scan_before_returning() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let root = tempdir()?;
        std::fs::write(root.path().join("already-local.txt"), b"local content")?;

        let resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                serde_json::json!({
                    "name": "Initial Scan Gate",
                    "rootPath": root.path().to_str().expect("utf-8 temp path"),
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().expect("share id").to_owned();

        let entry = state
            .mirror_state
            .get_entry(&share_id, "already-local.txt")
            .await?;
        assert!(
            entry.is_some(),
            "shareCreate should return only after the watcher initial scan records local files"
        );

        Ok(())
    })
    .await
}

/// A directory that already holds a file, moved into the watched root, has its
/// contents published.
///
/// `notify` describes the move with a single event for the directory itself and
/// emits nothing for the files already inside it — installing a watch on a new
/// directory does not enumerate what is already there. A consumer that reacts
/// only to the named path therefore publishes the directory's name and none of
/// its contents, and nothing re-reads the tree to recover them.
///
/// Spec: specs/watcher-behavior.md § "Change Detection" [WATCH-011]
#[tokio::test]
async fn a_directory_moved_in_with_contents_is_published() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let root = tempdir()?;

        let resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                serde_json::json!({
                    "name": "Moved Directory Publish",
                    "rootPath": root.path().to_str().expect("utf-8 temp path"),
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().expect("share id").to_owned();

        // Build the tree outside the watched root, then move it in whole: one
        // rename, no per-file events.
        let staging = tempdir()?;
        let staged = staging.path().join("nested");
        std::fs::create_dir(&staged)?;
        std::fs::write(staged.join("hello.txt"), b"hello from a moved directory")?;
        std::fs::rename(&staged, root.path().join("nested"))?;

        common::support::wait_until(Duration::from_secs(10), Duration::from_millis(100), || {
            let state = state.clone();
            let share_id = share_id.clone();
            async move {
                // The document, not `mirror_state`: the read-mirror records a
                // local file as `LocalExtra` on its own, so a row there proves
                // nothing about publication.
                let Ok(space_id) = kinhive_backend::domain::space::SpaceId::from_str(&share_id)
                else {
                    return Ok(false);
                };
                let Some(doc) = state
                    .docs
                    .open(kinhive_backend::doc_keys::namespace_from_space_id(space_id))
                    .await?
                else {
                    return Ok(false);
                };
                let key = kinhive_backend::doc_keys::file_key("nested/hello.txt");
                Ok(doc
                    .get_one(
                        iroh_docs::store::Query::single_latest_per_key()
                            .key_exact(Bytes::from(key.into_bytes())),
                    )
                    .await?
                    .is_some())
            }
        })
        .await?;

        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Root Path Validation"
#[tokio::test]
async fn share_join_rejects_system_mount_download_target() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Join Target Guard","rootPath":null}"#,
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
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite, "rootPath": "/proc" }).to_string(),
                )?)
                .await?;

            assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);
            let json = json_body(join_resp).await?;
            assert!(
                json["error"]
                    .as_str()
                    .expect("error should be string")
                    .contains("invalid rootPath")
            );

            Ok(())
        })
        .await
    })
    .await
}

// ── Share CRUD ───────────────────────────────────────────────────────────────

/// Spec: specs/space-identity.md § "Space Creation"
#[tokio::test]
async fn share_create_returns_share_with_correct_fields() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"My Test Share","rootPath":null}"#,
            )?)
            .await?;

        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert!(json["id"].is_string(), "share.id should be a string");
        assert_eq!(json["name"], "My Test Share");
        assert_eq!(json["capability"], "Write");
        assert!(
            json["createdAt"].is_string(),
            "share.createdAt should be set"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Space Creation"
/// Spec: specs/space-identity.md § "Space Listing"
#[tokio::test]
async fn share_create_then_list_returns_it() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Listed Share","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(create_resp.status(), StatusCode::OK);
        let created = json_body(create_resp).await?;
        let created_id = created["id"].as_str().unwrap().to_owned();

        let list_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/sharesList")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list = json_body(list_resp).await?;
        let items = list.as_array().unwrap();
        assert_eq!(items.len(), 1, "list should contain exactly one share");
        assert_eq!(items[0]["id"], created_id);
        assert_eq!(items[0]["name"], "Listed Share");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn share_create_multiple_shares() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        for i in 0..3usize {
            let body = format!(r#"{{"name":"Share {}","rootPath":null}}"#, i);
            let resp = app
                .clone()
                .oneshot(post_json("/api/shareCreate", body)?)
                .await?;
            assert_eq!(resp.status(), StatusCode::OK);
        }

        let list_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/sharesList")
                    .body(Body::empty())?,
            )
            .await?;
        let list = json_body(list_resp).await?;
        assert_eq!(list.as_array().unwrap().len(), 3);
        Ok(())
    })
    .await
}
