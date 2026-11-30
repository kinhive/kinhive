//! A source root the process cannot write to publishes only, and nothing in
//! the lifecycle writes into it — not during the initial scan, the watcher,
//! share creation, the join from a second peer, conflict resolution, a
//! restart or a purge of the share itself.
//!
//! Syscall evidence: `tests/fixtures/write_probe.c` is preloaded into a
//! re-executed copy of this test binary, so every open/create/mkdir/rename/
//! unlink/chmod/xattr call the backend makes is recorded with its resolved
//! path — the same surface `strace -f -e trace=openat` would show. The child
//! run reports read-only opens under the source root (the scan really did
//! touch the files) and zero mutating calls there, while the joining peer's
//! writes appear under its own root: the probe is proven live in the same run
//! instead of passing by silence.

mod common;

use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use common::peer_auth::cross_whitelist;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, json_body, post_json, wait_until};
use common::sync_progress_query::get_sync_progress;
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;
use iroh_docs::store::Query;
use tower::ServiceExt;

const CHILD_ENV: &str = "KH_READ_ONLY_SOURCE_CHILD";
const PROBE_LOG_ENV: &str = "KH_PROBE_LOG";
const SOURCE_ENV: &str = "KH_READ_ONLY_SOURCE_ROOT";
const JOINER_ENV: &str = "KH_READ_ONLY_JOINER_ROOT";

/// Harness markers around the moment the test itself writes into the source
/// root to stage a post-share file. Backend calls inside the markers are still
/// checked; only the harness's own staging calls are excluded.
const DANCE_BEGIN: &str = "HARNESS-DANCE-BEGIN";
const DANCE_END: &str = "HARNESS-DANCE-END";

const CHILD_TEST: &str = "read_only_source_lifecycle_under_probe";

/// A source root the process cannot write to receives no mutating call: the
/// scan opens only.
///
/// Spec: specs/watcher-behavior.md § "Read-Only Source Roots" [WATCH-008]
#[test]
fn read_only_source_root_is_never_written() -> anyhow::Result<()> {
    let workspace = tempfile::tempdir()?;
    let source = workspace.path().join("source");
    std::fs::create_dir_all(source.join("reports"))?;
    std::fs::write(source.join("notes.txt"), b"vendor contracts live here\n")?;
    std::fs::write(source.join("reports/q1.csv"), b"region,total\nemea,42\n")?;
    std::fs::write(source.join("reports/q2.csv"), b"region,total\nemea,57\n")?;
    set_mode(&source.join("reports/q1.csv"), 0o444)?;
    set_mode(&source.join("reports/q2.csv"), 0o444)?;
    set_mode(&source.join("notes.txt"), 0o444)?;
    set_mode(&source.join("reports"), 0o555)?;
    set_mode(&source, 0o555)?;

    let joiner = workspace.path().join("joiner");
    std::fs::create_dir_all(&joiner)?;

    let source = std::fs::canonicalize(&source)?;
    let joiner = std::fs::canonicalize(&joiner)?;
    let log = workspace.path().join("write-probe.log");
    std::fs::File::create(&log)?;

    let shim = build_probe_shim(workspace.path())?;
    let output = Command::new(std::env::current_exe()?)
        .arg(CHILD_TEST)
        .arg("--nocapture")
        .arg("--test-threads=1")
        .env(CHILD_ENV, "1")
        .env(PROBE_LOG_ENV, &log)
        .env(SOURCE_ENV, &source)
        .env(JOINER_ENV, &joiner)
        .env("LD_PRELOAD", &shim)
        .env("RUST_BACKTRACE", "1")
        .output()?;

    let log_contents = std::fs::read_to_string(&log)?;
    let events = parse_probe_log_for(&log_contents, Some(&source), Some(&joiner));
    eprintln!("write probe: {}", events.summary(&source, &joiner));

    assert!(
        output.status.success(),
        "read-only-source lifecycle failed\n--- child stdout ---\n{}\n--- child stderr ---\n{}\n--- probe summary ---\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        events.summary(&source, &joiner)
    );

    assert!(
        events.unresolved.is_empty(),
        "the probe could not resolve {} path(s); an unresolved path cannot be cleared of a write: {:?}",
        events.unresolved.len(),
        &events.unresolved[..events.unresolved.len().min(5)]
    );
    assert!(
        events.source_mutations.is_empty(),
        "the source root saw {} mutating call(s): {:?}\n--- probe summary ---\n{}",
        events.source_mutations.len(),
        &events.source_mutations[..events.source_mutations.len().min(10)],
        events.summary(&source, &joiner)
    );
    assert!(
        events.source_read_opens >= 3,
        "the probe recorded only {} read-only open(s) under the source root, so the scan did not \
         run under it — the absence of writes proves nothing\n--- probe summary ---\n{}",
        events.source_read_opens,
        events.summary(&source, &joiner)
    );
    assert!(
        events.joiner_mutations > 0,
        "the probe recorded no write under the joining peer's root, so it would not have seen a \
         write into the source either\n--- probe summary ---\n{}",
        events.summary(&source, &joiner)
    );
    Ok(())
}

/// The lifecycle itself, run in a child process under the write probe.
///
/// Returns immediately in a normal test run: the parent starts it by name with
/// `CHILD_ENV=1`.
///
/// Spec: specs/watcher-behavior.md § "Read-Only Source Roots" [WATCH-009]
#[tokio::test(flavor = "multi_thread")]
async fn read_only_source_lifecycle_under_probe() -> anyhow::Result<()> {
    if std::env::var(CHILD_ENV).as_deref() != Ok("1") {
        return Ok(());
    }
    let source = PathBuf::from(std::env::var(SOURCE_ENV)?);
    let joiner = PathBuf::from(std::env::var(JOINER_ENV)?);
    let log = PathBuf::from(std::env::var(PROBE_LOG_ENV)?);
    let watched = ["notes.txt", "reports/q1.csv", "reports/q2.csv"];
    let dirs = [".", "reports"];
    let before = snapshot(&source, &watched, &dirs)?;

    // ── Share creation: the watcher starts and the initial scan publishes ────
    let node_a = TestNode::start().await?;
    let share = create_share(&node_a, "nas-source", Some(source.to_str().unwrap())).await?;
    let share_id = share["id"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("share create did not return an id: {share}"))?
        .to_owned();

    let progress = get_sync_progress(&node_a, &share_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no sync progress recorded for the read-only share"))?;
    assert_eq!(
        progress["phase"], "completed",
        "unexpected phase: {progress}"
    );
    assert_eq!(
        progress["isError"], false,
        "publish-only is not an error: {progress}"
    );
    assert!(
        progress["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Read-only source root"),
        "the share must report publishing-only mode: {progress}"
    );

    let published = published_keys(&node_a, &share_id).await?;
    assert_eq!(
        published,
        vec![
            "notes.txt".to_string(),
            "reports/q1.csv".to_string(),
            "reports/q2.csv".to_string()
        ],
        "the initial scan must publish every file from the read-only source"
    );

    // ── Join: a second peer mirrors the content into a writable root ────────
    let ticket = generate_ticket(&node_a, &share_id, "Read").await?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let (status, body) = join_share_raw(
        &node_b,
        &ticket.ticket,
        &ticket.entitlement_id,
        Some(joiner.to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join must succeed: {body}");

    let joiner_root = joiner.clone();
    wait_until(Duration::from_secs(90), Duration::from_secs(1), || {
        let root = joiner_root.clone();
        async move {
            let Ok(bytes) = tokio::fs::read(root.join("notes.txt")).await else {
                return Ok(false);
            };
            Ok(bytes == b"vendor contracts live here\n"
                && tokio::fs::read(root.join("reports/q2.csv"))
                    .await
                    .map(|csv| csv == b"region,total\nemea,57\n")
                    .unwrap_or(false))
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("content did not reach the joining peer's root"))?;

    // ── Conflict resolution on a read-only root is refused, not attempted ───
    node_a
        .state
        .mirror_state
        .record_conflict(
            &share_id,
            "notes.txt",
            kinhive_backend::mirror_state::ConflictKind::IncomingSharedPathBlocked,
            "local file blocks sync",
        )
        .await?;
    let resp = node_a
        .app
        .clone()
        .oneshot(post_json(
            "/api/conflicts/resolve",
            serde_json::json!({
                "shareId": &share_id,
                "relativePath": "notes.txt",
                "kind": "incoming_shared_path_blocked",
                "strategy": "keep_remote",
            })
            .to_string(),
        )?)
        .await?;
    let status = resp.status();
    let body = json_body(resp).await?;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "resolving into a read-only source must be refused: {body}"
    );

    let before_dance = snapshot(&source, &watched, &dirs)?;
    assert_eq!(
        before, before_dance,
        "the source entries or directories changed during share creation, the join or conflict \
         resolution"
    );

    // ── Restart: the staging write is the harness's, not the backend's ──────
    append_marker(&log, DANCE_BEGIN)?;
    set_mode(&source, 0o755)?;
    std::fs::write(
        source.join("after-restart.txt"),
        b"added after the share existed\n",
    )?;
    set_mode(&source, 0o555)?;
    append_marker(&log, DANCE_END)?;
    let after_dance = snapshot(&source, &watched, &dirs)?;

    let data_dir = node_a.close_returning_dir().await;
    let node_a = TestNode::start_in(data_dir).await?;
    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let node = &node_a;
        let share_id = share_id.clone();
        async move {
            Ok(published_keys(node, &share_id)
                .await?
                .contains(&"after-restart.txt".to_string()))
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("the restarted watcher did not publish the new file"))?;

    let progress = get_sync_progress(&node_a, &share_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no sync progress after the restart"))?;
    assert!(
        progress["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Read-only source root"),
        "the restarted share must stay in publishing-only mode: {progress}"
    );

    // ── Removal: purging an owned share leaves its read-only source intact ──
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let resp = node_a
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareRemove",
            serde_json::json!({ "shareId": &share_id, "purge": true }).to_string(),
        )?)
        .await?;
    let status = resp.status();
    let body = json_body(resp).await?;
    assert_eq!(status, StatusCode::OK, "purging the share failed: {body}");
    assert!(
        !matches!(node_a.state.docs.open(doc_id).await, Ok(Some(_))),
        "a purged share must drop its document"
    );

    // ── The source's own entries and directories are unchanged ──────────────
    let end = snapshot(&source, &watched, &dirs)?;
    assert_eq!(
        after_dance, end,
        "the source entries or directories changed during the restart or the share removal"
    );

    node_b.close().await;
    node_a.close().await;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct EntryMeta {
    inode: u64,
    len: u64,
    mode: u32,
    mtime: (i64, i64),
    ctime: (i64, i64),
    nlink: u64,
}

fn snapshot(
    root: &Path,
    names: &[&str],
    dirs: &[&str],
) -> anyhow::Result<Vec<(String, EntryMeta)>> {
    let mut entries = Vec::new();
    for name in names.iter().copied().chain(dirs.iter().copied()) {
        let path = root.join(name);
        let meta = std::fs::symlink_metadata(&path)?;
        entries.push((
            name.to_string(),
            EntryMeta {
                inode: meta.ino(),
                len: meta.len(),
                mode: meta.mode(),
                mtime: (meta.mtime(), meta.mtime_nsec()),
                ctime: (meta.ctime(), meta.ctime_nsec()),
                nlink: meta.nlink(),
            },
        ));
    }
    Ok(entries)
}

fn set_mode(path: &Path, mode: u32) -> anyhow::Result<()> {
    let mut perms = std::fs::metadata(path)?.permissions();
    perms.set_mode(mode);
    std::fs::set_permissions(path, perms)?;
    Ok(())
}

fn append_marker(log: &Path, marker: &str) -> anyhow::Result<()> {
    let mut file = std::fs::OpenOptions::new().append(true).open(log)?;
    writeln!(file, "{marker}")?;
    Ok(())
}

fn build_probe_shim(out_dir: &Path) -> anyhow::Result<PathBuf> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/write_probe.c");
    let shim = out_dir.join("libwrite_probe.so");
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let output = Command::new(&cc)
        .args(["-shared", "-fPIC", "-O2", "-Wall", "-o"])
        .arg(&shim)
        .arg(&source)
        .arg("-ldl")
        .output()
        .map_err(|err| anyhow::anyhow!("failed to run {cc} for the write probe: {err}"))?;
    anyhow::ensure!(
        output.status.success(),
        "{cc} failed to build the write probe: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(shim)
}

async fn published_keys(node: &TestNode, share_id: &str) -> anyhow::Result<Vec<String>> {
    use futures_util::StreamExt;

    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let doc = node
        .state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("doc {share_id} is not open"))?;
    let stream = doc
        .get_many(Query::single_latest_per_key().key_prefix("file:"))
        .await?;
    tokio::pin!(stream);
    let mut keys = Vec::new();
    while let Some(entry) = stream.next().await {
        keys.push(String::from_utf8_lossy(&entry?.key()[5..]).to_string());
    }
    keys.sort();
    Ok(keys)
}

#[derive(Default)]
struct ProbeEvents {
    source_mutations: Vec<String>,
    source_read_opens: usize,
    joiner_mutations: usize,
    unresolved: Vec<String>,
    total: usize,
}

impl ProbeEvents {
    fn summary(&self, source: &Path, joiner: &Path) -> String {
        format!(
            "{} probe call(s); source: {} read open(s), {} mutating; joiner: {} mutating; {} unresolved\nsource={} joiner={}",
            self.total,
            self.source_read_opens,
            self.source_mutations.len(),
            self.joiner_mutations,
            self.unresolved.len(),
            source.display(),
            joiner.display()
        )
    }
}

fn parse_probe_log_for(
    contents: &str,
    source: Option<&Path>,
    joiner: Option<&Path>,
) -> ProbeEvents {
    let mut events = ProbeEvents::default();
    let mut in_dance = false;
    for line in contents.lines() {
        if line == DANCE_BEGIN {
            in_dance = true;
            continue;
        }
        if line == DANCE_END {
            in_dance = false;
            continue;
        }
        let Some(rest) = line.strip_prefix("EV\t") else {
            continue;
        };
        let mut fields = rest.splitn(3, '\t');
        let op = fields.next().unwrap_or_default();
        let mutating = fields.next() == Some("1");
        let path = fields.next().unwrap_or_default();
        events.total += 1;

        if path.starts_with('?') {
            events.unresolved.push(line.to_string());
            continue;
        }
        let path_buf = Path::new(path);
        if source.is_some_and(|root| path_buf.starts_with(root)) {
            if mutating {
                if !in_dance {
                    events.source_mutations.push(format!("{op} {path}"));
                }
            } else {
                events.source_read_opens += 1;
            }
        }
        if mutating && joiner.is_some_and(|root| path_buf.starts_with(root)) && !in_dance {
            events.joiner_mutations += 1;
        }
    }
    events
}

#[cfg(test)]
mod probe_log_tests {
    use super::{ProbeEvents, parse_probe_log_for};
    use std::path::Path;

    const SOURCE: &str = "/data/nas/source";
    const JOINER: &str = "/data/joiner";

    fn parse(log: &str) -> ProbeEvents {
        parse_probe_log_for(log, Some(Path::new(SOURCE)), Some(Path::new(JOINER)))
    }

    #[test]
    fn read_only_opens_are_not_mutations() {
        let events = parse("EV\topen64\t0\t/data/nas/source/notes.txt\n");
        assert_eq!(events.source_read_opens, 1);
        assert!(events.source_mutations.is_empty());
    }

    #[test]
    fn a_write_into_the_source_is_reported() {
        let events = parse("EV\topenat\t1\t/data/nas/source/.bl-tmp-7\n");
        assert_eq!(events.source_mutations.len(), 1);
        assert!(events.source_mutations[0].starts_with("openat"));
    }

    #[test]
    fn a_sibling_prefix_is_not_the_source_root() {
        let events = parse("EV\tcreat\t1\t/data/nas/source-copy/file.txt\n");
        assert!(events.source_mutations.is_empty());
    }

    #[test]
    fn joiner_writes_are_counted_separately() {
        let events = parse("EV\trenameat\t1\t/data/joiner/notes.txt\n");
        assert_eq!(events.joiner_mutations, 1);
        assert!(events.source_mutations.is_empty());
    }

    #[test]
    fn the_harness_dance_is_excluded() {
        let events = parse(concat!(
            "EV\topen64\t0\t/data/nas/source/notes.txt\n",
            "HARNESS-DANCE-BEGIN\n",
            "EV\topen64\t1\t/data/nas/source/after-restart.txt\n",
            "HARNESS-DANCE-END\n",
            "EV\topen64\t0\t/data/nas/source/notes.txt\n",
        ));
        assert!(events.source_mutations.is_empty());
        assert_eq!(events.source_read_opens, 2);
    }

    #[test]
    fn an_unresolved_path_fails_closed() {
        let events = parse("EV\topenat\t1\t?relative-name\n");
        assert_eq!(events.unresolved.len(), 1);
    }
}
