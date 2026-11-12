//! Regression test for `incremental_scan` Phase 2 content-modification checks
//! on collision-aliased files and directories (`DOC-KEY-012`).

mod common;

use std::time::Duration;

use common::support::{TestNode, json_body, post_json, wait_until};
use http::StatusCode;
use iroh_docs::store::Query;
use kinhive_backend::sync::NameMappingReason;
use kinhive_backend::sync::name_map::CompatEntry;
use tempfile::tempdir;
use tower::ServiceExt;

struct EnvGuard {
    saved: Vec<(&'static str, Option<String>)>,
}

impl EnvGuard {
    fn set(vars: &[(&'static str, &'static str)]) -> Self {
        let mut saved = Vec::with_capacity(vars.len());
        for &(k, v) in vars {
            saved.push((k, std::env::var(k).ok()));
            unsafe {
                std::env::set_var(k, v);
            }
        }
        Self { saved }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (k, old) in self.saved.drain(..) {
            match old {
                Some(v) => unsafe {
                    std::env::set_var(k, v);
                },
                None => unsafe {
                    std::env::remove_var(k);
                },
            }
        }
    }
}

/// On the polling path (`incremental_scan`), an in-place content modification
/// does not alter the parent directory's `mtime`, so Phase 1 hits the
/// `CachedDir` short-circuit and Phase 2 must stat the actual on-disk path —
/// including when the file or an ancestor directory is materialized under a
/// collision alias (`DOC-KEY-012`).
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-012]
#[tokio::test(flavor = "multi_thread")]
async fn polling_scan_detects_in_place_edits_of_collision_aliased_files() -> anyhow::Result<()> {
    let _env = EnvGuard::set(&[
        ("WATCHER_FORCE_POLLING", "true"),
        ("WATCHER_POLL_MIN_SECS", "1"),
    ]);

    let node = TestNode::start().await?;
    let root = tempdir()?;

    // Create the space first without a root so we can pre-seed the name map
    // and aliased on-disk files before starting the polling watcher.
    let resp = node
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            r#"{"name":"Polling Alias Stat","rootPath":null}"#,
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let share = json_body(resp).await?;
    let share_id = share["id"].as_str().expect("share id").to_owned();
    let space_id: kinhive_backend::SpaceId = share_id.parse()?;
    let doc_id: iroh_docs::NamespaceId = share_id.parse()?;

    let alias_file = "a\u{F000} (case conflict 1).txt";
    let alias_dir = "Docs\u{F000} (case conflict 1)";
    node.state
        .mirror_state
        .upsert_name_map(
            &share_id,
            &CompatEntry {
                wire_path: b"a.txt".to_vec(),
                local_path: Some(alias_file.as_bytes().to_vec()),
                reason: NameMappingReason::CaseCollision,
            },
        )
        .await?;
    node.state
        .mirror_state
        .upsert_name_map(
            &share_id,
            &CompatEntry {
                wire_path: b"docs".to_vec(),
                local_path: Some(alias_dir.as_bytes().to_vec()),
                reason: NameMappingReason::CaseCollision,
            },
        )
        .await?;

    std::fs::write(root.path().join(alias_file), b"v1")?;
    std::fs::create_dir_all(root.path().join(alias_dir))?;
    std::fs::write(root.path().join(alias_dir).join("note.txt"), b"dir-v1")?;

    // Tick 1: initial incremental_scan populates CachedDir and publishes v1.
    let startup = node
        .state
        .watchers
        .start_watcher(space_id, root.path().to_path_buf())
        .await?;
    startup.wait_initial_scan(Duration::from_secs(10)).await?;

    let doc = node.state.docs.open(doc_id).await?.expect("doc must exist");
    let v1_entry = doc
        .get_one(Query::single_latest_per_key().key_exact("file:a.txt"))
        .await?
        .expect("file:a.txt published on initial scan");
    let v1_hash = v1_entry.content_hash();

    let dir_v1_entry = doc
        .get_one(Query::single_latest_per_key().key_exact("file:docs/note.txt"))
        .await?
        .expect("file:docs/note.txt published on initial scan");
    let dir_v1_hash = dir_v1_entry.content_hash();

    // Modify both files IN PLACE (std::fs::write truncates/overwrites existing
    // inodes without adding/removing directory entries, so root & alias_dir
    // directory mtimes stay unchanged and Tick 2 takes the CachedDir fast path).
    std::fs::write(root.path().join(alias_file), b"v2-longer-content")?;
    std::fs::write(
        root.path().join(alias_dir).join("note.txt"),
        b"dir-v2-longer-content",
    )?;

    wait_until(Duration::from_secs(6), Duration::from_millis(100), || {
        let doc = doc.clone();
        async move {
            let a_updated = doc
                .get_one(Query::single_latest_per_key().key_exact("file:a.txt"))
                .await?
                .is_some_and(|e| e.content_hash() != v1_hash);
            let nested_updated = doc
                .get_one(Query::single_latest_per_key().key_exact("file:docs/note.txt"))
                .await?
                .is_some_and(|e| e.content_hash() != dir_v1_hash);
            Ok(a_updated && nested_updated)
        }
    })
    .await?;

    node.close().await;
    Ok(())
}
