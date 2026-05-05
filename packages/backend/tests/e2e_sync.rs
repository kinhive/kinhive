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
mod support;

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use http::StatusCode;
use support::{TestNode, wait_until};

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
/// Spec: specs/sync-reconciliation.md § "Change Detection"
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

/// Joining with a Write ticket starts a watcher on node B (active watcher count
/// increments when rootPath is plumbed through the ticket's embedded meta:rootPath).
/// Without a stored rootPath on the doc this just verifies the share appears with
/// Write capability — the watcher only starts when rootPath is present.
#[tokio::test(flavor = "multi_thread")]
async fn write_ticket_join_returns_write_capability() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let share = create_share(&node_a, "e2e-write", None).await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Write").await?;
    let (status, joined) = join_share_raw(&node_b, &ticket, &ent_id, None).await?;

    assert_eq!(status, StatusCode::OK, "write ticket join should succeed");
    assert_eq!(
        joined["capability"], "Write",
        "joined share should carry Write capability"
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

    let (status, body) = join_share_raw(
        &node_b,
        &ticket,
        "00000000-0000-0000-0000-000000000000",
        None,
    )
    .await?;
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

    let (status, body) = join_share_raw(&node_b, &ticket_one, &ent_two, None).await?;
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
        .oneshot(crate::support::post_json(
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

// ── Multi-entitlement-per-ticket use cases ──────────────────────────────────
//
// Why multiple entitlements per ticket exist:
//   A single ticket string is the *transport* artefact (carries just the
//   doc id + node addr + capability seal).  Each entitlement is the *grant*
//   bound atomically to one consumer node id.  Issuing a ticket with N
//   entitlements means: "give the same logical share to up to N distinct
//   peers, each binding tracked independently for revoke/audit/policy".
//   Use cases:
//     • Onboarding a small workgroup with one OOB ticket distribution.
//     • Issuing N "single-use" device admissions; each device claims its
//       own entitlement, leaving the others untouched.
//     • Differentiated revocation: revoke one device without invalidating
//       the others or having to re-issue the ticket.

/// Two distinct nodes can each claim a separate entitlement from the same
/// ticket and both end up with the share.
#[tokio::test(flavor = "multi_thread")]
async fn multi_entitlement_ticket_two_distinct_joiners() -> anyhow::Result<()> {
    use tower::ServiceExt;

    let node_owner = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let node_c = TestNode::start().await?;

    let share = create_share(&node_owner, "e2e-multi-ent", None).await?;
    let share_id = share["id"].as_str().unwrap();

    let resp = node_owner
        .app
        .clone()
        .oneshot(crate::support::post_json(
            "/api/shareTicket",
            serde_json::json!({
                "docId": share_id,
                "mode": "Read",
                "entitlementCount": 2,
            })
            .to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let json = crate::support::json_body(resp).await?;
    let ticket = json["ticket"].as_str().unwrap().to_string();
    let ents = json["entitlements"].as_array().unwrap();
    assert_eq!(
        ents.len(),
        2,
        "shareTicket should return 2 entitlements; got {json}"
    );
    let ent_b = ents[0]["entitlementId"].as_str().unwrap().to_string();
    let ent_c = ents[1]["entitlementId"].as_str().unwrap().to_string();
    assert_ne!(ent_b, ent_c, "entitlement ids must be distinct");

    cross_whitelist(&node_owner, &node_b);
    cross_whitelist(&node_owner, &node_c);

    let (status_b, body_b) = join_share_raw(&node_b, &ticket, &ent_b, None).await?;
    assert_eq!(
        status_b,
        StatusCode::OK,
        "B should join with its own entitlement; body = {body_b}"
    );

    let (status_c, body_c) = join_share_raw(&node_c, &ticket, &ent_c, None).await?;
    assert_eq!(
        status_c,
        StatusCode::OK,
        "C should join with its own entitlement; body = {body_c}"
    );

    node_owner.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// An entitlement that has already been claimed by another node must not be
/// re-claimable by a different node, even when the ticket itself is shared.
#[tokio::test(flavor = "multi_thread")]
async fn multi_entitlement_ticket_prevents_reuse_by_other_node() -> anyhow::Result<()> {
    use tower::ServiceExt;

    let node_owner = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let node_c = TestNode::start().await?;

    let share = create_share(&node_owner, "e2e-multi-ent-reuse", None).await?;
    let share_id = share["id"].as_str().unwrap();

    let resp = node_owner
        .app
        .clone()
        .oneshot(crate::support::post_json(
            "/api/shareTicket",
            serde_json::json!({
                "docId": share_id,
                "mode": "Read",
                "entitlementCount": 2,
            })
            .to_string(),
        )?)
        .await?;
    let json = crate::support::json_body(resp).await?;
    let ticket = json["ticket"].as_str().unwrap().to_string();
    let ents = json["entitlements"].as_array().unwrap();
    let ent_first = ents[0]["entitlementId"].as_str().unwrap().to_string();

    cross_whitelist(&node_owner, &node_b);
    cross_whitelist(&node_owner, &node_c);

    let (status_b, _) = join_share_raw(&node_b, &ticket, &ent_first, None).await?;
    assert_eq!(status_b, StatusCode::OK);

    let (status_c, body_c) = join_share_raw(&node_c, &ticket, &ent_first, None).await?;
    assert_eq!(
        status_c,
        StatusCode::FORBIDDEN,
        "second node must not be able to reuse a claimed entitlement; body = {body_c}"
    );

    node_owner.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

// ─── bidirectional sync tests ────────────────────────────────────────────────

/// When node B joins with a Write ticket and a rootPath, a watcher starts on
/// B's side. Files created by B should be ingested and eventually sync to A.
///
/// Spec: specs/sync-reconciliation.md § "Bidirectional Sync"
#[tokio::test(flavor = "multi_thread")]
async fn write_joiner_file_syncs_to_owner() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(&node_a, "e2e-bidir", Some(root_a.path().to_str().unwrap())).await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Write").await?;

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
    assert_eq!(joined["capability"], "Write");

    // Give B's watcher time to start
    tokio::time::sleep(Duration::from_secs(2)).await;

    // Node B creates a file in its watched directory
    tokio::fs::write(root_b_path.join("from-b.txt"), b"hello from node B").await?;

    // Wait for B's watcher to ingest and push to Iroh doc, then A picks it up
    let expected_a = root_a.path().join("from-b.txt");
    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let expected_a = expected_a.clone();
        async move { Ok(expected_a.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("from-b.txt did not appear in A's rootPath within 45s"))?;

    let content = tokio::fs::read(&expected_a).await?;
    assert_eq!(content, b"hello from node B");

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Both nodes write different files concurrently in a bidirectional share.
/// Both files should eventually appear in both root paths.
///
/// Spec: specs/sync-reconciliation.md § "Bidirectional Sync"
#[tokio::test(flavor = "multi_thread")]
async fn bidirectional_concurrent_writes_both_visible() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;

    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-bidir-conc",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    let GeneratedTicket {
        ticket,
        entitlement_id: ent_id,
    } = generate_ticket(&node_a, share_id, "Write").await?;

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

    // Give watchers time to start on both sides
    tokio::time::sleep(Duration::from_secs(2)).await;

    // Both nodes write files concurrently
    tokio::fs::write(root_a.path().join("from-a.txt"), b"A's file").await?;
    tokio::fs::write(root_b.path().join("from-b.txt"), b"B's file").await?;

    // Wait for both files to appear on both sides
    let file_a_on_b = root_b.path().join("from-a.txt");
    let file_b_on_a = root_a.path().join("from-b.txt");

    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let a = file_a_on_b.clone();
        let b = file_b_on_a.clone();
        async move { Ok(a.exists() && b.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("concurrent files did not appear on both sides within 45s"))?;

    // Verify content
    assert_eq!(tokio::fs::read(&file_a_on_b).await?, b"A's file");
    assert_eq!(tokio::fs::read(&file_b_on_a).await?, b"B's file");

    node_a.close().await;
    node_b.close().await;
    Ok(())
}
