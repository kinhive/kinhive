//! The owner's watcher: turns filesystem changes under an owned v2 Space's
//! root into signed heads.
//!
//! Every wake-up scans the whole root and hands it to the sequencer, which
//! signs at most one head for it. A scan stats every file and reads only those
//! whose length or modification time moved (`ScanMemory`), so the head always
//! describes the tree as a whole and no event ordering has to be reconstructed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use anyhow::{Context, Result, anyhow, bail};

use super::manifest::ScanMemory;
use super::{SnapshotFile, SpaceV2Service};
use crate::AppState;
use crate::domain::sync_reducer::SyncEvent;
use crate::fs::ignore_patterns::IgnoreMatcher;
use crate::fs::watcher::{RescanOutcome, normalize_relative_path_with_names, root_identity};
use crate::fs::watcher_config::WatcherRuntimeConfig;
use crate::store::event_emitter::{emit_one_best_effort, sync_event};

/// Everything one walk of a root found.
struct ScannedRoot {
    files: Vec<SnapshotFile>,
    unreadable: Vec<String>,
    /// The root directory itself has no entries.
    empty: bool,
}

/// What the owner's scans of one root carry from pass to pass.
struct OwnerScan {
    ignore: IgnoreMatcher,
    memory: ScanMemory,
    /// The root directory as last seen with content in it.
    populated: Option<(u64, u64)>,
}

impl SpaceV2Service {
    /// Watches `root` and publishes its files as heads of the owned v2 Space
    /// `space_id`, waiting for the first scan (WATCH-007).
    ///
    /// A root that cannot be scanned is retried by the watcher, so a failure
    /// here is reported and never undoes the Space.
    pub async fn start_owner_watcher(state: &Arc<AppState>, space_id: &str, root: &Path) {
        if let Err(err) = Self::watch_and_wait(state, space_id, root).await {
            tracing::warn!(
                space_id,
                root = %root.display(),
                error = %format!("{err:#}"),
                "the space root is not fully published yet; the watcher keeps retrying"
            );
        }
    }

    async fn watch_and_wait(state: &Arc<AppState>, space_id: &str, root: &Path) -> Result<()> {
        let doc_id = space_id
            .parse::<crate::domain::space::SpaceId>()
            .map_err(|err| anyhow!("invalid space id: {err}"))?;
        let scan = Arc::new(tokio::sync::Mutex::new(OwnerScan {
            ignore: IgnoreMatcher::load(root).await,
            memory: ScanMemory::default(),
            populated: None,
        }));
        // Weak: the node's state owns the watcher task, not the reverse.
        let weak = Arc::downgrade(state);
        let (id, scan_root) = (space_id.to_owned(), root.to_path_buf());
        let startup = state
            .watchers
            .start_rescan_watcher(
                doc_id,
                root.to_path_buf(),
                WatcherRuntimeConfig::from_env(),
                move || {
                    let (weak, id, root, scan) =
                        (weak.clone(), id.clone(), scan_root.clone(), scan.clone());
                    async move { publish_root(&weak, &id, root, &mut *scan.lock().await).await }
                },
            )
            .await;
        emit_one_best_effort(
            &state.ticket_store,
            sync_event(
                space_id,
                SyncEvent::WatcherStarted {
                    share_id: space_id.to_owned(),
                    root_path: root.to_string_lossy().into_owned(),
                },
            ),
        )
        .await;
        startup
            .wait_initial_scan(WatcherRuntimeConfig::from_env().initial_scan_timeout)
            .await
    }

    /// Restores the watcher of every owned v2 Space that has a root. The first
    /// scans run in the background: they hash whole trees.
    pub fn restore_owner_watchers(state: &Arc<AppState>) {
        for (space_id, space) in state.space_v2.spaces_snapshot() {
            let Some(root) = space.state.root_path.clone() else {
                continue;
            };
            if space.state.purged || !state.space_v2.is_owner(&space_id) {
                continue;
            }
            let state = state.clone();
            tokio::spawn(async move {
                Self::start_owner_watcher(&state, &space_id, Path::new(&root)).await;
            });
        }
    }
}

/// One pass: scan the root, sequence what it holds.
async fn publish_root(
    state: &Weak<AppState>,
    space_id: &str,
    root: PathBuf,
    scan: &mut OwnerScan,
) -> Result<RescanOutcome> {
    let Some(state) = state.upgrade() else {
        return Ok(RescanOutcome::Stopped);
    };
    if !state.space_v2.is_owner(space_id) {
        return Ok(RescanOutcome::Stopped);
    }
    scan.ignore.refresh(&root).await;
    let identity = root_identity(&root);
    let ignore = std::mem::replace(&mut scan.ignore, IgnoreMatcher::empty());
    let (walk_state, walk_id, walk_root) = (state.clone(), space_id.to_owned(), root.clone());
    let (ignore, scanned) = tokio::task::spawn_blocking(move || {
        let scanned = scan_root(&walk_state, &walk_id, &walk_root, &ignore);
        (ignore, scanned)
    })
    .await
    .context("root scan task panicked")?;
    scan.ignore = ignore;
    let scanned = scanned?;

    // An unmounted disk leaves an empty mount point behind. Reading that as
    // "every file was deleted" would delete them on every holder, so an empty
    // root counts only for the directory this watcher has seen with content.
    if scanned.empty {
        if (identity.is_none() || scan.populated != identity)
            && state.space_v2.has_live_entries(space_id)
        {
            bail!(
                "{} is empty but the space has published files; not publishing deletions",
                root.display()
            );
        }
    } else {
        scan.populated = identity;
    }

    scan.memory.unreadable = scanned.unreadable;
    let outcome = SpaceV2Service::sequence_scan(
        &state,
        space_id,
        &scanned.files,
        &mut scan.memory,
        crate::services::window_service::now_secs(),
    )
    .await?;
    Ok(
        if !scan.memory.skipped.is_empty() || !scan.memory.unreadable.is_empty() {
            RescanOutcome::Incomplete
        } else if outcome.sequenced {
            RescanOutcome::Changed
        } else {
            RescanOutcome::Idle
        },
    )
}

/// Walks `root` and names every publishable file by its wire path: symlinks,
/// ignored paths and reserved local-only names are left out (DOC-KEY-012,
/// WATCH-002).
fn scan_root(
    state: &AppState,
    space_id: &str,
    root: &Path,
    ignore: &IgnoreMatcher,
) -> Result<ScannedRoot> {
    let mut scanned = ScannedRoot {
        files: Vec::new(),
        unreadable: Vec::new(),
        empty: true,
    };
    let wire_path = |path: &Path| {
        normalize_relative_path_with_names(path, root, Some(&state.mirror_state), space_id, ignore)
    };
    let walk = walkdir::WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            !entry.file_type().is_dir() || !ignore.excludes_path(entry.path(), root, true)
        });
    for entry in walk {
        let (path, metadata) = match entry {
            Ok(entry) if entry.depth() == 0 => {
                if !entry.file_type().is_dir() {
                    bail!("{} is not a directory", root.display());
                }
                continue;
            }
            Ok(entry) => {
                scanned.empty = false;
                if !entry.file_type().is_file() {
                    continue;
                }
                let metadata = entry.metadata();
                (entry.into_path(), metadata)
            }
            Err(err) if err.depth() == 0 => {
                return Err(err).with_context(|| format!("read {}", root.display()));
            }
            Err(err) => {
                scanned.empty = false;
                let Some(path) = err.path().map(Path::to_path_buf) else {
                    return Err(err).with_context(|| format!("read {}", root.display()));
                };
                (path, Err(err))
            }
        };
        let Some(wire) = wire_path(&path) else {
            continue;
        };
        match metadata {
            Ok(metadata) => scanned.files.push(SnapshotFile {
                path: wire,
                source: path,
                mtime_secs: metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|time| time.as_secs()),
            }),
            // Gone between the listing and the stat: a deletion like any other.
            Err(err)
                if err
                    .io_error()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) => {}
            Err(err) => {
                tracing::warn!(space_id, path = %path.display(), error = %err, "unreadable path in the space root");
                scanned.unreadable.push(wire);
            }
        }
    }
    Ok(scanned)
}
