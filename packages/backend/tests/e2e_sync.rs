//! End-to-end integration tests for the two-peer sync flow.
//!
//! Each test uses **two real Iroh nodes** (in-process, different temp dirs)
//! communicating over local QUIC.  HTTP API calls are made via Tower's
//! in-process `oneshot` helper — no TCP listener is needed.
//!
//! Cleanup is automatic: `tempfile::TempDir` deletes its directory on drop and
//! `TestNode::close()` shuts down the Iroh endpoint.
//!
//! # Auth / whitelist in tests
//!
//! The whitelist is enforced at the QUIC layer: Alice rejects incoming
//! connections from unknown peers.  In the production ticket-join flow Bob
//! whitelists Alice (extracted from the ticket), **but Alice never learns
//! Bob's ID**, so Alice would reject Bob's sync connection.
//!
//! Tests that exercise actual Iroh QUIC sync therefore call
//! `cross_whitelist(&node_a, &node_b)` to simulate mutual trust. The one-way
//! auth gap is a known production limitation; a proper fix requires iroh-docs
//! sync events to propagate Bob's ID back to Alice on first successful sync.
//!
//! # CI notes
//! - No Docker, no external services, no open ports required.
//! - Tests are `#[tokio::test]` and are fully parallel-safe (each pair of nodes
//!   uses unique temp dirs and unique Iroh keypairs).
//! - A generous per-test timeout (`#[tokio::test(flavor = "multi_thread")]`) is
//!   used because real QUIC handshakes can take a moment in resource-limited CI.

mod common;

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use common::support::{TestNode, get_request, json_body, post_json, wait_until};
use http::StatusCode;

use common::peer_auth::cross_whitelist;
use common::share_list_query::list_shares;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::sync_progress_query::get_sync_progress;
use common::ticket_string_helper::{GeneratedTicket, generate_ticket};

fn watcher_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

struct EnvOverrideGuard {
    saved: Vec<(String, Option<String>)>,
}

impl EnvOverrideGuard {
    fn set(vars: &[(&str, &str)]) -> Self {
        let mut saved = Vec::with_capacity(vars.len());
        for (k, v) in vars {
            saved.push(((*k).to_string(), std::env::var(k).ok()));
            unsafe {
                std::env::set_var(k, v);
            }
        }
        Self { saved }
    }
}

impl Drop for EnvOverrideGuard {
    fn drop(&mut self) {
        for (k, old) in self.saved.drain(..) {
            match old {
                Some(v) => unsafe {
                    std::env::set_var(&k, v);
                },
                None => unsafe {
                    std::env::remove_var(&k);
                },
            }
        }
    }
}

// ─── tests ───────────────────────────────────────────────────────────────────

/// Basic create → ticket → join flow: node B receives the share and it appears
/// in its shares list with Read capability.
#[tokio::test(flavor = "multi_thread")]
async fn two_nodes_join_share_appears_in_list() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let share = create_share(&node_a, "e2e-basic", None).await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;

    let (status, joined) = join_share_raw(&node_b, &ticket, &ent_id, None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "join should succeed; resp: {}",
        joined
    );
    assert_eq!(joined["capability"], "Read");

    // Share should appear in B's list
    let list = list_shares(&node_b).await?;
    let items = list.as_array().unwrap();
    assert!(
        items.iter().any(|s| s["id"] == joined["id"]),
        "joined share should appear in node B's list"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// shareJoin must return promptly even when the share has no files yet (empty
/// manifest).  Regression test for the inline `sync_read_mirror_once` hang.
#[tokio::test(flavor = "multi_thread")]
async fn join_empty_share_returns_within_timeout() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    // Create a share with a rootPath (triggers the read-mirror path on join)
    let root_a = tempfile::tempdir()?;
    let share = create_share(&node_a, "e2e-empty", Some(root_a.path().to_str().unwrap())).await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;

    let root_b = tempfile::tempdir()?;

    // Join must complete within 3 seconds — previously it blocked for ~10s
    let result = tokio::time::timeout(Duration::from_secs(3), async {
        join_share_raw(
            &node_b,
            &ticket,
            &ent_id,
            Some(root_b.path().to_str().unwrap()),
        )
        .await
    })
    .await;

    assert!(
        result.is_ok(),
        "shareJoin should return within 3 seconds for an empty share"
    );
    let (status, _) = result.unwrap()?;
    assert_eq!(status, StatusCode::OK);

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// A file written to node A's rootPath is eventually mirrored to node B's
/// rootPath after joining with a Read ticket.
///
/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-005]
#[tokio::test(flavor = "multi_thread")]
async fn file_syncs_from_owner_to_reader() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-filesync",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    // Write a file into A's watched directory
    let test_file = root_a.path().join("hello.txt");
    tokio::fs::write(&test_file, b"hello from peer A").await?;

    // Wait for the watcher to pick up the file and push it into the Iroh doc
    // (watcher polls every 2s)
    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;

    // Mutually whitelist so Alice accepts Bob's incoming QUIC sync connection.
    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let root_b_path = root_b.path().to_path_buf();

    let (status, _) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join should succeed");

    // Poll for the file to appear under B's rootPath (up to 30s)
    let expected = root_b_path.join("hello.txt");
    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let expected = expected.clone();
        async move { Ok(expected.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("hello.txt did not appear in B's rootPath within 30s"))?;

    let content = tokio::fs::read(&expected).await?;
    assert_eq!(content, b"hello from peer A", "file content should match");

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Validates mtime-sensitive update detection with same-size content changes.
///
/// We intentionally rewrite `same-size.txt` from `"AA"` to `"BB"` so file
/// size stays constant and update detection must rely on mtime.  This is a
/// practical cross-platform check for NTFS/ext4/APFS-style filesystems.
///
/// Spec: specs/watcher-behavior.md § "Change Detection"
#[tokio::test(flavor = "multi_thread")]
async fn same_size_update_syncs_via_mtime_detection() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-mtime-same-size",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    let owner_file = root_a.path().join("same-size.txt");
    tokio::fs::write(&owner_file, b"AA").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;
    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let root_b_path = root_b.path().to_path_buf();
    let (status, _) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    let expected = root_b_path.join("same-size.txt");
    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let expected = expected.clone();
        async move {
            let bytes = tokio::fs::read(&expected).await.unwrap_or_default();
            Ok(bytes == b"AA")
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("initial same-size.txt content did not sync within 30s"))?;

    // Keep size unchanged but change content to force mtime-based detection.
    tokio::fs::write(&owner_file, b"BB").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let expected = expected.clone();
        async move {
            let bytes = tokio::fs::read(&expected).await.unwrap_or_default();
            Ok(bytes == b"BB")
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("same-size mtime update did not sync within 30s"))?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Polling fallback must not produce false removals when a wide directory is
/// truncated in cache and then scanned repeatedly without filesystem changes.
#[tokio::test(flavor = "current_thread")]
#[allow(clippy::await_holding_lock)] // Lock serializes env mutations; single-thread runtime prevents deadlock.
async fn polling_wide_directory_does_not_false_remove_files() -> anyhow::Result<()> {
    let _env_lock = watcher_env_lock()
        .lock()
        .expect("watcher env lock poisoned");
    let _env = EnvOverrideGuard::set(&[
        ("WATCHER_FORCE_POLLING", "true"),
        ("WATCHER_POLL_MIN_SECS", "1"),
        ("WATCHER_POLL_MAX_SECS", "1"),
        ("WATCHER_CACHE_MAX_FILES_PER_DIR", "2"),
        ("WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR", "64"),
    ]);

    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-poll-wide-dir-no-false-remove",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    // Create a wide directory that exceeds cache limits to force truncation.
    let file_count = 10_usize;
    for i in 0..file_count {
        let path = root_a.path().join(format!("f{i:02}.txt"));
        tokio::fs::write(path, format!("payload-{i}").into_bytes()).await?;
    }

    // Allow owner polling scans to ingest all files before join.
    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;
    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let root_b_path = root_b.path().to_path_buf();
    let (status, _) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    // First convergence: all files appear on the reader.
    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let root_b_path = root_b_path.clone();
        async move {
            for i in 0..file_count {
                if !root_b_path.join(format!("f{i:02}.txt")).exists() {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("wide-directory initial sync did not converge in time"))?;

    // Let several additional polling scans run with no changes.
    tokio::time::sleep(Duration::from_secs(4)).await;

    // No false removals: all files remain present with expected content.
    for i in 0..file_count {
        let path = root_b_path.join(format!("f{i:02}.txt"));
        assert!(path.exists(), "{} should still exist", path.display());
        let bytes = tokio::fs::read(path).await?;
        assert_eq!(bytes, format!("payload-{i}").into_bytes());
    }

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// A genuine 0-byte file written to the owner's watched directory is synced to
/// the reader as an empty file.  Also verifies that when the file is later
/// updated with content, the updated content is synced correctly.
///
/// Previously 0-byte files were silently skipped because iroh-docs rejects
/// empty blobs.  The watcher now stores a 1-byte null sentinel; the reader
/// uses the companion `meta:file:` size field to reconstruct the true empty
/// file.
///
/// Spec: specs/sync-reconciliation.md § "Zero-Byte File Handling"
#[tokio::test(flavor = "multi_thread")]
async fn zero_byte_file_syncs_to_reader() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-zero-byte-sync",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    // Write a genuine 0-byte file.
    let empty_file = root_a.path().join("empty.txt");
    tokio::fs::write(&empty_file, b"").await?;

    // Wait for the watcher to ingest: notify mode ≈ 500 ms debounce; polling fallback ≈ 2 s.
    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;
    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let root_b_path = root_b.path().to_path_buf();
    let (status, _) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join should succeed");

    // Phase 1: 0-byte file arrives at reader as an empty file.
    let expected = root_b_path.join("empty.txt");
    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let expected = expected.clone();
        async move { Ok(expected.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("empty.txt did not appear in reader root within 30s"))?;

    let content = tokio::fs::read(&expected).await?;
    assert_eq!(content.len(), 0, "synced file must be 0 bytes");

    // Phase 2: owner writes content; update syncs to reader.
    tokio::fs::write(&empty_file, b"now has content").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let expected = expected.clone();
        async move {
            let bytes = tokio::fs::read(&expected).await.unwrap_or_default();
            Ok(bytes == b"now has content")
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("updated content did not sync to reader within 30s"))?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Mix of 0-byte and non-empty files in the same share all sync correctly.
///
/// Spec: specs/sync-reconciliation.md § "Zero-Byte File Handling"
#[tokio::test(flavor = "multi_thread")]
async fn zero_byte_and_nonempty_files_sync_together() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-zero-byte-mixed",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    tokio::fs::write(root_a.path().join("zero.txt"), b"").await?;
    tokio::fs::write(root_a.path().join("also_zero.txt"), b"").await?;
    tokio::fs::write(root_a.path().join("nonempty.txt"), b"hello").await?;

    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;
    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let root_b_path = root_b.path().to_path_buf();
    let (status, _) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let root_b_path = root_b_path.clone();
        async move {
            let zero = tokio::fs::read(root_b_path.join("zero.txt"))
                .await
                .unwrap_or(vec![0xff]);
            let also_zero = tokio::fs::read(root_b_path.join("also_zero.txt"))
                .await
                .unwrap_or(vec![0xff]);
            let nonempty = tokio::fs::read(root_b_path.join("nonempty.txt"))
                .await
                .unwrap_or_default();
            Ok(zero.is_empty() && also_zero.is_empty() && nonempty == b"hello")
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("not all files (including 0-byte) appeared within 30s"))?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Joining via an invite produces a Read capability share on node B.
/// The invite system only supports Read mode.
#[tokio::test(flavor = "multi_thread")]
async fn invite_join_returns_read_capability() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let share = create_share(&node_a, "e2e-read-invite", None).await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;
    let (status, joined) = join_share_raw(&node_b, &ticket, &ent_id, None).await?;

    assert_eq!(status, StatusCode::OK, "invite join should succeed");
    assert_eq!(
        joined["capability"], "Read",
        "joined share should carry Read capability"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// After joining with a rootPath, the sync progress endpoint should eventually
/// return a entry for the share (not 404).
#[tokio::test(flavor = "multi_thread")]
async fn sync_progress_tracked_after_join() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-progress",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;

    let root_b = tempfile::tempdir()?;
    let (status, joined) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    let joined_id = joined["id"].as_str().unwrap().to_owned();

    // Poll until progress is available (background sync may not have started yet)
    wait_until(Duration::from_secs(15), Duration::from_millis(500), || {
        let node_b = &node_b;
        let joined_id = joined_id.clone();
        async move { Ok(get_sync_progress(node_b, &joined_id).await?.is_some()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("sync progress never appeared for joined share"))?;

    let progress = get_sync_progress(&node_b, &joined_id).await?.unwrap();
    assert!(
        progress["phase"].is_string(),
        "progress should have a phase string"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// A share joined with a Read ticket and rootPath eventually reaches the
/// "completed" phase in its sync progress.
#[tokio::test(flavor = "multi_thread")]
async fn sync_reaches_completed_phase() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    // Put one file on A so the manifest is non-empty
    tokio::fs::write(root_a.path().join("data.txt"), b"content").await?;

    let share = create_share(
        &node_a,
        "e2e-complete",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    // Give watcher time to ingest the file before generating the ticket
    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;

    // Mutually whitelist so Alice accepts Bob's incoming QUIC sync connection.
    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let (status, joined) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    let joined_id = joined["id"].as_str().unwrap().to_owned();

    // Wait for "completed" phase (up to 60s — Iroh doc sync may take a moment)
    wait_until(Duration::from_secs(60), Duration::from_secs(1), || {
        let node_b = &node_b;
        let joined_id = joined_id.clone();
        async move {
            let progress = get_sync_progress(node_b, &joined_id).await?;
            Ok(progress.map(|p| p["phase"] == "completed").unwrap_or(false))
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("sync never reached 'completed' phase"))?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Multiple files written by the owner all appear on the reader.
#[tokio::test(flavor = "multi_thread")]
async fn multiple_files_sync_to_reader() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    for i in 0..5 {
        tokio::fs::write(
            root_a.path().join(format!("file{i}.txt")),
            format!("content {i}"),
        )
        .await?;
    }

    let share = create_share(&node_a, "e2e-multi", Some(root_a.path().to_str().unwrap())).await?;
    let share_id = share["id"].as_str().unwrap();

    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;

    // Mutually whitelist so Alice accepts Bob's incoming QUIC sync connection.
    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let root_b_path = root_b.path().to_path_buf();

    let (status, _) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    // Wait for all 5 files to appear in B's rootPath
    wait_until(Duration::from_secs(60), Duration::from_secs(1), || {
        let root_b_path = root_b_path.clone();
        async move {
            let mut count = 0u8;
            for i in 0..5 {
                if root_b_path.join(format!("file{i}.txt")).exists() {
                    count += 1;
                }
            }
            Ok(count == 5)
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("not all 5 files appeared in B's rootPath within 60s"))?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

// ── Foreign-ticket entitlement enforcement ──────────────────────────────────

/// Joining a foreign ticket with a wrong entitlement id should be rejected by
/// the owner via the entitlement-claim protocol.
#[tokio::test(flavor = "multi_thread")]
async fn foreign_ticket_join_rejects_unknown_entitlement() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let share = create_share(&node_a, "e2e-ent-unknown", None).await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket { ticket, .. } = generate_ticket(&node_a, share_id, "Read").await?;
    cross_whitelist(&node_a, &node_b);

    // Parse the invite and replace the entitlement_id with a bogus one.
    let mut invite = kinhive_backend::space_invite::SpaceInvite::from_string_repr(&ticket)?;
    invite.entitlement_id = "00000000-0000-0000-0000-000000000000".to_string();
    let modified = invite.to_string_repr();

    let (status, body) = join_share_raw(&node_b, &modified, "ignored", None).await?;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "join with bogus entitlement should be denied; body = {body}"
    );
    assert!(
        body["error"].as_str().unwrap_or("").contains("entitlement"),
        "denial reason should mention entitlement; body = {body}"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Joining a foreign ticket with an entitlement that belongs to a *different*
/// ticket on the same owner must be denied.
#[tokio::test(flavor = "multi_thread")]
async fn foreign_ticket_join_rejects_entitlement_from_other_ticket() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    // Use two distinct shares so the second ticket string differs from the
    // first; iroh deterministically returns the same ticket bytes for the
    // same (doc, node, mode), which collides on a single share.
    let share_one = create_share(&node_a, "e2e-ent-cross-1", None).await?;
    let share_one_id = share_one["id"].as_str().unwrap();
    let share_two = create_share(&node_a, "e2e-ent-cross-2", None).await?;
    let share_two_id = share_two["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket: ticket_one, ..
    } = generate_ticket(&node_a, share_one_id, "Read").await?;
    let GeneratedTicket {
        entitlement_id: ent_two,
        ..
    } = generate_ticket(&node_a, share_two_id, "Read").await?;
    cross_whitelist(&node_a, &node_b);

    // Construct a modified invite: take invite for share_one but swap in
    // ent_two (which belongs to a different ticket/share).
    let mut invite = kinhive_backend::space_invite::SpaceInvite::from_string_repr(&ticket_one)?;
    invite.entitlement_id = ent_two;
    let modified = invite.to_string_repr();

    let (status, body) = join_share_raw(&node_b, &modified, "ignored", None).await?;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "join with cross-ticket entitlement should be denied; body = {body}"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Joining a foreign ticket with a revoked entitlement must be denied.
#[tokio::test(flavor = "multi_thread")]
async fn foreign_ticket_join_rejects_revoked_entitlement() -> anyhow::Result<()> {
    use tower::ServiceExt;

    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let share = create_share(&node_a, "e2e-ent-revoked", None).await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;
    cross_whitelist(&node_a, &node_b);

    let revoke_resp = node_a
        .app
        .clone()
        .oneshot(post_json(
            "/api/entitlements/revoke",
            serde_json::json!({ "entitlementId": ent_id }).to_string(),
        )?)
        .await?;
    assert_eq!(revoke_resp.status(), StatusCode::OK);

    let (status, body) = join_share_raw(&node_b, &ticket, &ent_id, None).await?;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "join with revoked entitlement must be denied; body = {body}"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

// ── Multi-invite use cases ───────────────────────────────────────────────────
//
// In the invite model each `/api/invites/create` call is idempotent while the
// underlying ticket is Pending.  Once claimed, a subsequent create re-issues
// with a fresh entitlement.  These tests exercise that lifecycle.

/// Two distinct nodes each join with their own invite for the same share.
/// Each node gets a separate share so the invites have independent entitlements.
#[tokio::test(flavor = "multi_thread")]
async fn two_node_join_with_separate_invites() -> anyhow::Result<()> {
    let node_owner = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let node_c = TestNode::start().await?;

    let share_b = create_share(&node_owner, "e2e-multi-invite-b", None).await?;
    let share_b_id = share_b["id"].as_str().unwrap();
    let share_c = create_share(&node_owner, "e2e-multi-invite-c", None).await?;
    let share_c_id = share_c["id"].as_str().unwrap();

    let gen_b = generate_ticket(&node_owner, share_b_id, "Read").await?;
    let gen_c = generate_ticket(&node_owner, share_c_id, "Read").await?;

    cross_whitelist(&node_owner, &node_b);
    cross_whitelist(&node_owner, &node_c);

    let (status_b, body_b) =
        join_share_raw(&node_b, &gen_b.ticket, &gen_b.entitlement_id, None).await?;
    assert_eq!(
        status_b,
        StatusCode::OK,
        "B should join with first invite; body = {body_b}"
    );

    let (status_c, body_c) =
        join_share_raw(&node_c, &gen_c.ticket, &gen_c.entitlement_id, None).await?;
    assert_eq!(
        status_c,
        StatusCode::OK,
        "C should join with second invite; body = {body_c}"
    );

    node_owner.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// An invite that has already been claimed by one node must not be
/// re-claimable by a different node.
#[tokio::test(flavor = "multi_thread")]
async fn invite_prevents_reuse_by_other_node() -> anyhow::Result<()> {
    let node_owner = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let node_c = TestNode::start().await?;

    let share = create_share(&node_owner, "e2e-invite-reuse", None).await?;
    let share_id = share["id"].as_str().unwrap();

    let invite = generate_ticket(&node_owner, share_id, "Read").await?;

    cross_whitelist(&node_owner, &node_b);
    cross_whitelist(&node_owner, &node_c);

    let (status_b, _) =
        join_share_raw(&node_b, &invite.ticket, &invite.entitlement_id, None).await?;
    assert_eq!(status_b, StatusCode::OK);

    // Second node tries to use the same invite → should be denied
    let (status_c, body_c) =
        join_share_raw(&node_c, &invite.ticket, &invite.entitlement_id, None).await?;
    assert_eq!(
        status_c,
        StatusCode::FORBIDDEN,
        "second node must not be able to reuse a claimed invite; body = {body_c}"
    );

    node_owner.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

// ─── read-only invite sync tests ─────────────────────────────────────────────

/// When node B joins with a Read invite and a rootPath, files created by B
/// must NOT sync back to A — the invite system only grants Read capability.
///
/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
#[tokio::test(flavor = "multi_thread")]
async fn read_invite_joiner_file_does_not_sync_to_owner() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    // Seed A with a file so we know sync works in the owner→joiner direction
    tokio::fs::write(root_a.path().join("from-a.txt"), b"owner file").await?;

    let share = create_share(
        &node_a,
        "e2e-read-noback",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;

    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let root_b_path = root_b.path().to_path_buf();

    let (status, joined) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(joined["capability"], "Read");

    // Wait for A's file to arrive on B (proves sync channel works)
    wait_until(Duration::from_secs(60), Duration::from_secs(1), || {
        let p = root_b_path.join("from-a.txt");
        async move { Ok(p.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("from-a.txt did not appear in B's rootPath within 60s"))?;

    // Node B creates a file locally
    tokio::fs::write(root_b_path.join("from-b.txt"), b"hello from B").await?;

    // Give ample time — the file must NOT appear on A
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(
        !root_a.path().join("from-b.txt").exists(),
        "Read-mode joiner's file must not sync back to owner"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Owner writes a file after joiner has connected via Read invite.
/// The file should appear on B's side (owner→joiner direction works).
///
/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
#[tokio::test(flavor = "multi_thread")]
async fn read_invite_owner_write_syncs_to_joiner() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-read-fwd",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Read").await?;

    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;

    let (status, _) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);

    // Give sync time to establish
    tokio::time::sleep(Duration::from_secs(2)).await;

    // Owner writes a file after joiner is connected
    tokio::fs::write(root_a.path().join("late-file.txt"), b"late write").await?;

    let target = root_b.path().join("late-file.txt");
    wait_until(Duration::from_secs(60), Duration::from_secs(1), || {
        let t = target.clone();
        async move { Ok(t.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("late-file.txt did not appear in B's rootPath within 60s"))?;

    assert_eq!(tokio::fs::read(&target).await?, b"late write");

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

// ── Cross-OS name scenario (Story 71) ────────────────────────────────────────

/// The four names the story's scenario shares: a colon, a literal backslash, a
/// case pair. All four are legal on every OS and must survive the wire.
const AWKWARD_NAMES: [&str; 4] = ["meeting 10:30.txt", "a\\b", "A.txt", "a.txt"];

fn awkward_content(name: &str) -> Vec<u8> {
    format!("payload of {name}").into_bytes()
}

/// Write the scenario's names into `root`, each with distinct content.
fn write_awkward_names(root: &std::path::Path) -> std::io::Result<()> {
    for name in AWKWARD_NAMES {
        std::fs::write(root.join(name), awkward_content(name))?;
    }
    Ok(())
}

/// Entry names directly under `dir`, as raw bytes.
fn dir_entry_names(dir: &std::path::Path) -> std::io::Result<Vec<Vec<u8>>> {
    use std::os::unix::ffi::OsStrExt;

    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        names.push(entry?.file_name().as_bytes().to_vec());
    }
    names.sort();
    Ok(names)
}

async fn wait_for_entry_names(
    dir: &std::path::Path,
    expected: &[&[u8]],
    timeout: Duration,
) -> anyhow::Result<()> {
    let dir = dir.to_path_buf();
    let expected: Vec<Vec<u8>> = expected.iter().map(|name| name.to_vec()).collect();
    wait_until(timeout, Duration::from_millis(500), || {
        let dir = dir.clone();
        let expected = expected.clone();
        async move {
            let names = dir_entry_names(&dir)?;
            Ok(expected.iter().all(|want| names.contains(want)))
        }
    })
    .await
    .map_err(|_| {
        let seen = dir_entry_names(&dir).unwrap_or_default();
        anyhow::anyhow!(
            "expected entries {:?} in {} within {:?}; saw {:?}",
            expected
                .iter()
                .map(|name| String::from_utf8_lossy(name).into_owned())
                .collect::<Vec<_>>(),
            dir.display(),
            timeout,
            seen.iter()
                .map(|name| String::from_utf8_lossy(name).into_owned())
                .collect::<Vec<_>>()
        )
    })
}

async fn get_compat_entries(node: &TestNode, share_id: &str) -> anyhow::Result<serde_json::Value> {
    use tower::ServiceExt;

    let resp = node
        .app
        .clone()
        .oneshot(get_request(&format!("/api/shares/{share_id}/compat"))?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK, "compat list should answer");
    json_body(resp).await
}

async fn get_conflicts(node: &TestNode, share_id: &str) -> anyhow::Result<serde_json::Value> {
    use tower::ServiceExt;

    let resp = node
        .app
        .clone()
        .oneshot(get_request(&format!(
            "/api/shareConflicts?shareId={share_id}"
        ))?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK, "conflict list should answer");
    json_body(resp).await
}

/// A Linux sharer's `meeting 10:30.txt`, `a\b`, `A.txt` and `a.txt` reach a
/// Linux joiner byte for byte, with identical content, no compatibility entry
/// and no conflict.
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-002]
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-004]
#[tokio::test(flavor = "multi_thread")]
async fn awkward_names_reach_a_linux_joiner_verbatim() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    write_awkward_names(root_a.path())?;

    let share = create_share(
        &node_a,
        "e2e-awkward-names",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_string();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, &share_id, "Read").await?;

    cross_whitelist(&node_a, &node_b);

    let root_b = tempfile::tempdir()?;
    let (status, joined) = join_share_raw(
        &node_b,
        &ticket,
        &ent_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "join should succeed; resp: {joined}"
    );
    let joined_id = joined["id"].as_str().unwrap().to_string();

    let expected: Vec<&[u8]> = AWKWARD_NAMES.iter().map(|name| name.as_bytes()).collect();
    wait_for_entry_names(root_b.path(), &expected, Duration::from_secs(90)).await?;

    // Byte-exact names, and nothing else: a producer that rewrote `\` to `/`
    // would land `a` as a directory instead of `a\b`.
    let mut names = dir_entry_names(root_b.path())?;
    names.sort();
    let mut expected_sorted: Vec<Vec<u8>> = expected.iter().map(|name| name.to_vec()).collect();
    expected_sorted.sort();
    assert_eq!(
        names, expected_sorted,
        "the joiner's root holds exactly the four shared names"
    );

    for name in AWKWARD_NAMES {
        let landed = tokio::fs::read(root_b.path().join(name)).await?;
        assert_eq!(
            landed,
            awkward_content(name),
            "{name} must carry its own content"
        );
    }

    let compat = get_compat_entries(&node_b, &joined_id).await?;
    assert_eq!(
        compat.as_array().expect("compat array").len(),
        0,
        "no name needed mapping on a case-sensitive root: {compat}"
    );

    let conflicts = get_conflicts(&node_b, &joined_id).await?;
    assert_eq!(
        conflicts.as_array().expect("conflict array").len(),
        0,
        "no conflict is recorded for names any OS allows: {conflicts}"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// The same share on a case-insensitive mirror root materializes three names
/// verbatim, aliases the fold collision, and lists exactly one
/// `CaseCollision` compatibility row.
///
/// The colliding name is published *after* the plain one has landed, which is
/// the sequence the acceptance criterion describes ("already containing
/// `A.txt` … when a peer publishes `file:a.txt`"): the manifest carries no
/// order guarantee, so a single batch could deliver either spelling first and
/// the winner would be an artefact of arrival order rather than of the policy.
///
/// The joiner's root is injected through the policy cache the sync cycle reads,
/// which means the read-mirror loop has to start after the injection: a normal
/// root-path join probes the (case-sensitive) tempdir and starts the loop in
/// the same call. The join therefore runs without a root path and the mirror is
/// wired up here, the same shape `polling_alias_scan.rs` uses to pre-seed state
/// before the first scan.
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-010]
#[tokio::test(flavor = "multi_thread")]
async fn case_insensitive_joiner_aliases_the_fold_collision() -> anyhow::Result<()> {
    use kinhive_backend::sync::{FsCapabilities, LocalNamePolicy, NameTarget};

    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    // The three names that materialize verbatim; `a.txt` follows later.
    let verbatim = ["meeting 10:30.txt", "a\\b", "A.txt"];
    for name in verbatim {
        std::fs::write(root_a.path().join(name), awkward_content(name))?;
    }

    let share = create_share(
        &node_a,
        "e2e-awkward-case",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_string();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, &share_id, "Read").await?;

    cross_whitelist(&node_a, &node_b);

    let (status, joined) = join_share_raw(&node_b, &ticket, &ent_id, None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "join should succeed; resp: {joined}"
    );
    let joined_id = joined["id"].as_str().unwrap().to_string();

    let root_b = tempfile::tempdir()?;
    node_b
        .state
        .mirror_state
        .upsert_read_mirror_root(&joined_id, root_b.path().to_str().unwrap())
        .await?;
    node_b.state.mirror_state.set_local_name_policy(
        &joined_id,
        LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: true,
                normalization_insensitive: false,
            },
        ),
    );
    let space_id: kinhive_backend::SpaceId = joined_id.parse()?;
    kinhive_backend::services::share_service::start_read_sync_background(
        node_b.state.clone(),
        space_id,
        root_b.path().to_path_buf(),
    )
    .await;

    let expected_verbatim: Vec<&[u8]> = verbatim.iter().map(|name| name.as_bytes()).collect();
    wait_for_entry_names(root_b.path(), &expected_verbatim, Duration::from_secs(90)).await?;

    // `A.txt` is now the plain sibling on the mirror root; the colliding
    // spelling arrives afterwards and must take the first free alias.
    let alias = "a\u{F000} (case conflict 1).txt";
    std::fs::write(root_a.path().join("a.txt"), awkward_content("a.txt"))?;

    let expected: Vec<&[u8]> = vec![
        b"meeting 10:30.txt".as_slice(),
        b"a\\b".as_slice(),
        b"A.txt".as_slice(),
        alias.as_bytes(),
    ];
    wait_for_entry_names(root_b.path(), &expected, Duration::from_secs(90)).await?;

    let mut names = dir_entry_names(root_b.path())?;
    names.sort();
    let mut expected_sorted: Vec<Vec<u8>> = expected.iter().map(|name| name.to_vec()).collect();
    expected_sorted.sort();
    assert_eq!(
        names, expected_sorted,
        "three names verbatim plus one alias, and no plain `a.txt` overwriting `A.txt`"
    );

    for name in verbatim {
        assert_eq!(
            tokio::fs::read(root_b.path().join(name)).await?,
            awkward_content(name),
            "{name} must materialize verbatim"
        );
    }
    assert_eq!(
        tokio::fs::read(root_b.path().join(alias)).await?,
        awkward_content("a.txt"),
        "the aliased file carries the colliding name's content"
    );

    let compat = get_compat_entries(&node_b, &joined_id).await?;
    let rows = compat.as_array().expect("compat array");
    assert_eq!(
        rows.len(),
        1,
        "exactly one compatibility row for the fold collision: {compat}"
    );
    assert_eq!(rows[0]["wirePath"], "a.txt");
    assert_eq!(rows[0]["localPath"], "a (case conflict 1).txt");
    assert_eq!(rows[0]["reason"], "CaseCollision");
    assert_eq!(rows[0]["notMaterialized"], false);

    node_a.close().await;
    node_b.close().await;
    Ok(())
}
