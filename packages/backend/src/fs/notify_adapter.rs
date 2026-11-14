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
    /// Whether the event named a directory.
    ///
    /// The event stream cannot be trusted to answer this: a directory moved into
    /// the tree arrives as a rename, with no kind that says "folder". The
    /// adapter stats the path instead, and reports `false` for a path that no
    /// longer exists.
    ///
    /// A directory event covers a subtree the stream cannot describe — `notify`
    /// emits one event for the directory and nothing for the files already
    /// inside it, and installing a watch on a new directory does not enumerate
    /// what is already there. Consumers must re-read the subtree instead of
    /// acting on the named path alone.
    pub is_dir: bool,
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

/// Pure in-memory state machine for debouncing filesystem events.
///
/// Tracks pending file change events and coalesces rename/move patterns based
/// on the configured debounce window.  Because this type holds no async handles
/// or OS resources it is fully unit-testable without a real filesystem watcher.
///
/// ## Rename coalescing
///
/// - `ModifyKind::Name(RenameMode::Both)` events (Linux inotify, macOS FSEvents
///   in some modes) carry both source and destination in a single event — these
///   are mapped directly to [`FileChangeKind::Moved`] with `moved_from` set.
/// - A `Removed` event for path A followed by a `Created` / rename-target event
///   for path B within the same debounce window are coalesced into a single
///   `Moved { path: B, moved_from: Some(A) }` change.  This covers the pattern
///   used by many editors (save to temp file, then atomic rename into place).
pub struct DebounceState {
    pending: HashMap<PathBuf, PendingChange>,
    debounce: Duration,
}

impl DebounceState {
    /// Create a new debounce state with the given debounce window.
    pub fn new(debounce: Duration) -> Self {
        Self {
            pending: HashMap::new(),
            debounce,
        }
    }

    /// Number of events currently pending flush.
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    /// Returns `true` if there are no pending events.
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Process a raw `notify` event and update pending state accordingly.
    ///
    /// The event's deadline is set to `now + debounce`; an additional event
    /// for the same path within the window extends the deadline.
    pub fn process_event(&mut self, event: Event) {
        let deadline = Instant::now() + self.debounce;

        // Some backends emit both rename paths in a single event.
        if matches!(
            event.kind,
            EventKind::Modify(ModifyKind::Name(RenameMode::Both))
        ) && event.paths.len() >= 2
        {
            insert_pending_change(
                &mut self.pending,
                event.paths[1].clone(),
                PendingChange {
                    kind: FileChangeKind::Moved,
                    moved_from: Some(event.paths[0].clone()),
                    deadline,
                },
            );
            return;
        }

        let class = classify(&event.kind);
        for path in event.paths {
            match class {
                IncomingEventClass::Removed => {
                    insert_pending_change(
                        &mut self.pending,
                        path,
                        PendingChange {
                            kind: FileChangeKind::Removed,
                            moved_from: None,
                            deadline,
                        },
                    );
                }
                IncomingEventClass::CreatedOrRenameTarget => {
                    // If there is an existing Removed for a different path,
                    // coalesce both into a Moved.
                    let rename_source = self
                        .pending
                        .iter()
                        .find(|(candidate, entry)| {
                            **candidate != path && matches!(entry.kind, FileChangeKind::Removed)
                        })
                        .map(|(candidate, _)| candidate.clone());

                    if let Some(source) = rename_source {
                        self.pending.remove(&source);
                        insert_pending_change(
                            &mut self.pending,
                            path,
                            PendingChange {
                                kind: FileChangeKind::Moved,
                                moved_from: Some(source),
                                deadline,
                            },
                        );
                    } else {
                        insert_pending_change(
                            &mut self.pending,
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
                        &mut self.pending,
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

    /// Duration until the earliest pending event's deadline.
    ///
    /// Returns a minimum of 1 ms and a default of 50 ms when no events are
    /// pending (to prevent busy-looping in the caller's select loop).
    pub fn next_wait(&self) -> Duration {
        self.pending
            .values()
            .map(|entry| entry.deadline.saturating_duration_since(Instant::now()))
            .min()
            .unwrap_or(Duration::from_millis(50))
            .max(Duration::from_millis(1))
    }

    /// Drain and return all events whose deadline has passed.
    pub fn flush_ready(&mut self) -> Vec<FileChange> {
        self.flush_ready_at(Instant::now())
    }

    /// Drain and return all events whose deadline has passed at `now`.
    pub fn flush_ready_at(&mut self, now: Instant) -> Vec<FileChange> {
        let ready: Vec<PathBuf> = self
            .pending
            .iter()
            .filter(|(_, entry)| entry.deadline <= now)
            .map(|(path, _)| path.clone())
            .collect();

        ready
            .into_iter()
            .filter_map(|path| {
                // The event kind cannot say whether the path is a directory (a
                // directory moved in arrives as a rename), so ask the
                // filesystem at flush time — the tree has settled by now.
                let is_dir = path.is_dir();
                self.pending.remove(&path).map(|entry| FileChange {
                    path,
                    kind: entry.kind,
                    moved_from: entry.moved_from,
                    is_dir,
                })
            })
            .collect()
    }

    /// Drain and return all pending events immediately, regardless of deadline.
    pub fn flush_all(&mut self) -> Vec<FileChange> {
        let paths: Vec<PathBuf> = self.pending.keys().cloned().collect();
        paths
            .into_iter()
            .filter_map(|path| {
                let is_dir = path.is_dir();
                self.pending.remove(&path).map(|entry| FileChange {
                    path,
                    kind: entry.kind,
                    moved_from: entry.moved_from,
                    is_dir,
                })
            })
            .collect()
    }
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
        let mut state = DebounceState::new(debounce);

        loop {
            let wait = state.next_wait();

            tokio::select! {
                biased;

                msg = raw_rx.recv() => {
                    match msg {
                        Some(Ok(event)) => {
                            state.process_event(event);
                            if state.len() >= max_pending_changes {
                                let changes = state.flush_all();
                                if !changes.is_empty() {
                                    tracing::debug!(flush_reason = "max_pending", event_count = changes.len(), "debounce flush");
                                }
                                for change in changes {
                                    if debounced_tx.send(change).await.is_err() {
                                        return;
                                    }
                                }
                            }
                        }
                        Some(Err(e)) => {
                            tracing::error!(error = %e, "watch error");
                        }
                        None => return, // raw sender dropped → watcher gone
                    }
                }

                _ = tokio::time::sleep(wait) => {
                    let changes = state.flush_ready();
                    if !changes.is_empty() {
                        tracing::debug!(flush_reason = "deadline", event_count = changes.len(), "debounce flush");
                    }
                    for change in changes {
                        if debounced_tx.send(change).await.is_err() {
                            return;
                        }
                    }
                }
            }
        }
    });

    Ok((debounced_rx, handle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::EventKind;
    use notify::event::{CreateKind, ModifyKind, RemoveKind, RenameMode};
    use std::{path::PathBuf, time::Duration};

    fn make_event(kind: EventKind, paths: Vec<PathBuf>) -> Event {
        Event {
            kind,
            paths,
            attrs: Default::default(),
        }
    }

    #[test]
    fn removed_then_created_coalesces_to_moved() {
        let mut state = DebounceState::new(Duration::from_secs(100));
        let a = PathBuf::from("/share/a.txt");
        let b = PathBuf::from("/share/b.txt");

        state.process_event(make_event(
            EventKind::Remove(RemoveKind::File),
            vec![a.clone()],
        ));
        state.process_event(make_event(
            EventKind::Create(CreateKind::File),
            vec![b.clone()],
        ));

        let all = state.flush_all();
        assert_eq!(
            all.len(),
            1,
            "Remove+Create should coalesce to a single Moved"
        );
        assert_eq!(all[0].path, b);
        assert!(matches!(all[0].kind, FileChangeKind::Moved));
        assert_eq!(all[0].moved_from, Some(a));
    }

    #[test]
    fn removed_is_sticky_over_modify() {
        let mut state = DebounceState::new(Duration::from_secs(100));
        let p = PathBuf::from("/share/x.txt");

        state.process_event(make_event(
            EventKind::Remove(RemoveKind::File),
            vec![p.clone()],
        ));
        state.process_event(make_event(
            EventKind::Modify(ModifyKind::Any),
            vec![p.clone()],
        ));

        let all = state.flush_all();
        assert_eq!(all.len(), 1);
        assert!(
            matches!(all[0].kind, FileChangeKind::Removed),
            "Removed should not be downgraded to Modified"
        );
    }

    #[test]
    fn rename_both_event_coalesces_directly() {
        let mut state = DebounceState::new(Duration::from_secs(100));
        let a = PathBuf::from("/share/old.txt");
        let b = PathBuf::from("/share/new.txt");

        state.process_event(Event {
            kind: EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            paths: vec![a.clone(), b.clone()],
            attrs: Default::default(),
        });

        let all = state.flush_all();
        assert_eq!(all.len(), 1, "Name::Both should produce a single Moved");
        assert_eq!(all[0].path, b);
        assert!(matches!(all[0].kind, FileChangeKind::Moved));
        assert_eq!(all[0].moved_from, Some(a));
    }

    #[test]
    fn independent_modifications_remain_separate() {
        let mut state = DebounceState::new(Duration::from_secs(100));
        let p1 = PathBuf::from("/share/one.txt");
        let p2 = PathBuf::from("/share/two.txt");

        state.process_event(make_event(EventKind::Modify(ModifyKind::Any), vec![p1]));
        state.process_event(make_event(EventKind::Modify(ModifyKind::Any), vec![p2]));

        assert_eq!(
            state.len(),
            2,
            "two distinct paths should be tracked separately"
        );
        assert_eq!(state.flush_all().len(), 2);
    }

    #[test]
    fn rename_both_supersedes_earlier_removed_for_dest() {
        let mut state = DebounceState::new(Duration::from_secs(100));
        let a = PathBuf::from("/share/a.txt");
        let b = PathBuf::from("/share/b.txt");

        // OS emits Remove(b) before the paired Name::Both arrives.
        state.process_event(make_event(
            EventKind::Remove(RemoveKind::File),
            vec![b.clone()],
        ));
        state.process_event(Event {
            kind: EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            paths: vec![a.clone(), b.clone()],
            attrs: Default::default(),
        });

        let all = state.flush_all();
        assert_eq!(
            all.len(),
            1,
            "Name::Both should override the earlier Remove(b)"
        );
        assert_eq!(all[0].path, b);
        assert!(matches!(all[0].kind, FileChangeKind::Moved));
        assert_eq!(all[0].moved_from, Some(a));
    }

    #[test]
    fn flush_ready_at_allows_deadline_tests_without_sleep() {
        let mut state = DebounceState::new(Duration::from_secs(60));
        let p = PathBuf::from("/share/delayed.txt");

        state.process_event(make_event(
            EventKind::Modify(ModifyKind::Any),
            vec![p.clone()],
        ));

        // Before deadline: nothing flushes.
        assert!(state.flush_ready_at(Instant::now()).is_empty());

        // After deadline: the pending item flushes without sleeping.
        let flushed = state.flush_ready_at(Instant::now() + Duration::from_secs(61));
        assert_eq!(flushed.len(), 1);
        assert_eq!(flushed[0].path, p);
        assert!(matches!(flushed[0].kind, FileChangeKind::Modified));
    }
}
