//! Debounced OS-native filesystem watcher built on the `notify` crate.
//!
//! [`start_debounced_watcher`] sets up an OS-native recursive watcher
//! (inotify on Linux, FSEvents on macOS, ReadDirectoryChanges on Windows) and
//! coalesces rapid events into debounced [`FileChange`] notifications so that
//! short write bursts (editor swap files, atomic renames) produce at most one
//! ingest per file within the configurable debounce window.
//!
//! # Fallback
//!
//! Returns `Err` if the OS watcher cannot be initialised (e.g., inotify
//! instance limit reached).  Callers should fall back to polling in that case.

use std::{collections::HashMap, path::PathBuf, time::Duration};

use notify::{
    Event, EventKind, RecursiveMode, Watcher,
    event::{ModifyKind, RenameMode},
};
use tokio::{sync::mpsc, task::JoinHandle, time::Instant};

/// Kind of a debounced file change event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChangeKind {
    /// File was created, modified, or moved into the watched tree.
    Modified,
    /// File was deleted or moved out of the watched tree.
    Removed,
    /// File was moved or renamed within the watched tree.
    Moved,
}

/// A single debounced filesystem change.
#[derive(Debug)]
pub struct FileChange {
    pub path: PathBuf,
    pub kind: FileChangeKind,
    /// Source path for [`FileChangeKind::Moved`].
    pub moved_from: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct PendingChange {
    kind: FileChangeKind,
    moved_from: Option<PathBuf>,
    deadline: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IncomingEventClass {
    Removed,
    CreatedOrRenameTarget,
    Modified,
}

fn classify(kind: &EventKind) -> IncomingEventClass {
    match kind {
        EventKind::Remove(_) => IncomingEventClass::Removed,
        EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)) => {
            IncomingEventClass::CreatedOrRenameTarget
        }
        _ => IncomingEventClass::Modified,
    }
}

fn insert_pending_change(
    pending: &mut HashMap<PathBuf, PendingChange>,
    path: PathBuf,
    change: PendingChange,
) {
    pending
        .entry(path)
        .and_modify(|existing| {
            // Removed is sticky unless a move supersedes it.
            if matches!(change.kind, FileChangeKind::Moved) {
                existing.kind = FileChangeKind::Moved;
                existing.moved_from = change.moved_from.clone();
            } else if matches!(change.kind, FileChangeKind::Removed) {
                existing.kind = FileChangeKind::Removed;
                existing.moved_from = None;
            }
            existing.deadline = change.deadline;
        })
        .or_insert(change);
}

async fn flush_ready(
    pending: &mut HashMap<PathBuf, PendingChange>,
    debounced_tx: &mpsc::Sender<FileChange>,
    now: Instant,
) -> bool {
    let ready: Vec<PathBuf> = pending
        .iter()
        .filter(|(_, entry)| entry.deadline <= now)
        .map(|(path, _)| path.clone())
        .collect();

    for path in ready {
        if let Some(entry) = pending.remove(&path)
            && debounced_tx
                .send(FileChange {
                    path,
                    kind: entry.kind,
                    moved_from: entry.moved_from,
                })
                .await
                .is_err()
        {
            return false;
        }
    }

    true
}

async fn flush_all(
    pending: &mut HashMap<PathBuf, PendingChange>,
    debounced_tx: &mpsc::Sender<FileChange>,
) -> bool {
    let paths: Vec<PathBuf> = pending.keys().cloned().collect();
    for path in paths {
        if let Some(entry) = pending.remove(&path)
            && debounced_tx
                .send(FileChange {
                    path,
                    kind: entry.kind,
                    moved_from: entry.moved_from,
                })
                .await
                .is_err()
        {
            return false;
        }
    }

    true
}

/// Start a debounced OS-native recursive file watcher on `root`.
///
/// Returns `(rx, task_handle)`:
/// - `rx` — receives [`FileChange`] events after the debounce window expires.
/// - `task_handle` — abort to stop the OS watcher and the debounce loop.
///
/// Events within `debounce_ms` milliseconds of each other for the same path
/// are collapsed into a single notification. A [`FileChangeKind::Removed`]
/// event is "sticky": once a path is marked removed, subsequent modify events
/// within the same debounce window do not override it.
///
/// Returns `Err` if the OS watcher cannot be set up.
pub fn start_debounced_watcher(
    root: PathBuf,
    debounce_ms: u64,
    max_pending_changes: usize,
) -> anyhow::Result<(mpsc::Receiver<FileChange>, JoinHandle<()>)> {
    let (raw_tx, raw_rx) = tokio::sync::mpsc::unbounded_channel::<notify::Result<Event>>();

    // The closure is called from notify's internal OS thread.
    // `UnboundedSender::send` is non-blocking and thread-safe.
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let _ = raw_tx.send(res);
    })?;
    watcher.watch(&root, RecursiveMode::Recursive)?;

    let (debounced_tx, debounced_rx) = mpsc::channel::<FileChange>(256);
    let debounce = Duration::from_millis(debounce_ms);

    let handle = tokio::spawn(async move {
        // Move watcher into the task so it stays alive until the task is aborted.
        // Dropping it unregisters the OS watches.
        let _watcher = watcher;
        let mut raw_rx = raw_rx;
        let mut pending: HashMap<PathBuf, PendingChange> = HashMap::new();

        loop {
            // Calculate how long until the earliest pending event is ready to emit.
            let wait = pending
                .values()
                .map(|entry| entry.deadline.saturating_duration_since(Instant::now()))
                .min()
                .unwrap_or(Duration::from_millis(50))
                // Always yield at least 1 ms so the select! doesn't spin.
                .max(Duration::from_millis(1));

            tokio::select! {
                biased;

                msg = raw_rx.recv() => {
                    match msg {
                        Some(Ok(event)) => {
                            let deadline = Instant::now() + debounce;

                            // Notify often emits paired rename paths in one event.
                            if matches!(event.kind, EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
                                && event.paths.len() >= 2
                            {
                                insert_pending_change(
                                    &mut pending,
                                    event.paths[1].clone(),
                                    PendingChange {
                                        kind: FileChangeKind::Moved,
                                        moved_from: Some(event.paths[0].clone()),
                                        deadline,
                                    },
                                );
                            } else {
                                let class = classify(&event.kind);
                                for path in event.paths {
                                    match class {
                                        IncomingEventClass::Removed => {
                                            insert_pending_change(
                                                &mut pending,
                                                path,
                                                PendingChange {
                                                    kind: FileChangeKind::Removed,
                                                    moved_from: None,
                                                    deadline,
                                                },
                                            );
                                        }
                                        IncomingEventClass::CreatedOrRenameTarget => {
                                            let rename_source = pending
                                                .iter()
                                                .find(|(candidate, entry)| {
                                                    **candidate != path
                                                        && matches!(entry.kind, FileChangeKind::Removed)
                                                })
                                                .map(|(candidate, _)| candidate.clone());

                                            if let Some(source_path) = rename_source {
                                                pending.remove(&source_path);
                                                insert_pending_change(
                                                    &mut pending,
                                                    path,
                                                    PendingChange {
                                                        kind: FileChangeKind::Moved,
                                                        moved_from: Some(source_path),
                                                        deadline,
                                                    },
                                                );
                                            } else {
                                                insert_pending_change(
                                                    &mut pending,
                                                    path,
                                                    PendingChange {
                                                        kind: FileChangeKind::Modified,
                                                        moved_from: None,
                                                        deadline,
                                                    },
                                                );
                                            }
                                        }
                                        IncomingEventClass::Modified => {
                                            insert_pending_change(
                                                &mut pending,
                                                path,
                                                PendingChange {
                                                    kind: FileChangeKind::Modified,
                                                    moved_from: None,
                                                    deadline,
                                                },
                                            );
                                        }
                                    }
                                }
                            }

                            if pending.len() >= max_pending_changes
                                && !flush_all(&mut pending, &debounced_tx).await
                            {
                                return;
                            }
                        }
                        Some(Err(e)) => {
                            eprintln!("[NotifyAdapter] Watch error: {e}");
                        }
                        None => return, // raw sender dropped → watcher gone
                    }
                }

                _ = tokio::time::sleep(wait) => {
                    if !flush_ready(&mut pending, &debounced_tx, Instant::now()).await {
                        return;
                    }
                }
            }
        }
    });

    Ok((debounced_rx, handle))
}
