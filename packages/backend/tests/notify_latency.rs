//! Integration test for notify-backed watcher latency expectations.
//!
//! Validates that create/modify/delete events are observed within a 500 ms
//! target when using the notify adapter directly.

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use kinhive_backend::fs::notify_adapter::{self, FileChange, FileChangeKind};
use tempfile::tempdir;
use tokio::sync::mpsc;
use tokio::time::Instant;

async fn recv_matching_within(
    rx: &mut mpsc::Receiver<FileChange>,
    timeout: Duration,
    path: &PathBuf,
    expected_kind: FileChangeKind,
) -> Result<Duration> {
    let started = Instant::now();
    let deadline = started + timeout;

    loop {
        let now = Instant::now();
        if now >= deadline {
            anyhow::bail!(
                "did not receive {:?} for {} within {:?}",
                expected_kind,
                path.display(),
                timeout
            );
        }

        let wait = deadline.saturating_duration_since(now);
        let maybe = tokio::time::timeout(wait, rx.recv()).await?;
        let Some(change) = maybe else {
            anyhow::bail!("watcher channel closed before receiving expected event");
        };

        if change.path == *path && change.kind == expected_kind {
            return Ok(started.elapsed());
        }
    }
}

/// Spec: specs/watcher-behavior.md § "OS-Native Watching with Polling Fallback" [WATCH-004]
#[tokio::test(flavor = "multi_thread")]
async fn notify_create_modify_delete_detected_within_500ms() -> Result<()> {
    let root = tempdir()?;
    let file_path = root.path().join("latency.txt");

    // Use a debounce window below the 500 ms target to keep this test stable.
    let (mut rx, handle) =
        notify_adapter::start_debounced_watcher(root.path().to_path_buf(), 120, 128)?;

    // Give notify backend a brief moment to finish watcher registration.
    tokio::time::sleep(Duration::from_millis(80)).await;

    tokio::fs::write(&file_path, b"v1").await?;
    let create_latency = recv_matching_within(
        &mut rx,
        Duration::from_millis(500),
        &file_path,
        FileChangeKind::Modified,
    )
    .await?;

    tokio::fs::write(&file_path, b"v2").await?;
    let modify_latency = recv_matching_within(
        &mut rx,
        Duration::from_millis(500),
        &file_path,
        FileChangeKind::Modified,
    )
    .await?;

    tokio::fs::remove_file(&file_path).await?;
    let delete_latency = recv_matching_within(
        &mut rx,
        Duration::from_millis(500),
        &file_path,
        FileChangeKind::Removed,
    )
    .await?;

    // Helpful assertion messages when timing is close to threshold.
    assert!(
        create_latency <= Duration::from_millis(500),
        "create latency exceeded target: {:?}",
        create_latency
    );
    assert!(
        modify_latency <= Duration::from_millis(500),
        "modify latency exceeded target: {:?}",
        modify_latency
    );
    assert!(
        delete_latency <= Duration::from_millis(500),
        "delete latency exceeded target: {:?}",
        delete_latency
    );

    handle.abort();
    Ok(())
}
