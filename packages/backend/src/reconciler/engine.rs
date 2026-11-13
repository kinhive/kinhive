use super::ReconcilerConfig;
use crate::fs::selection::SelectionMatcher;
use crate::mirror_state::{ConflictKind, MirrorEntry, PathKind, SyncConflict};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};

/// A file entry in the incoming manifest from the owner's document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingManifestEntry {
    pub relative_path: String,
    pub content_hash: String,
    pub last_seen_revision: String,
}

/// An action the reconciler recommends applying to the local mirror.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ReconciliationAction {
    /// Download and materialise a new file that the owner just published.
    Create {
        relative_path: String,
        content_hash: String,
        last_seen_revision: String,
    },
    /// Re-download a file whose content hash has changed.
    Update {
        relative_path: String,
        old_content_hash: String,
        new_content_hash: String,
        last_seen_revision: String,
    },
    /// Remove a mirrored file the owner no longer shares.
    Delete { relative_path: String },
    /// Move a mirrored file to a new path; content is unchanged (same hash).
    ///
    /// Only emitted when [`ReconcilerConfig::detect_renames`] is `true` and a
    /// Delete/Create pair with matching hashes is found. Avoids re-downloading
    /// content that already exists locally under a different name.
    Rename {
        from_path: String,
        to_path: String,
        content_hash: String,
        last_seen_revision: String,
    },
    /// Record a shared path's metadata without materializing it: the path is
    /// selected out by the local selection file, so the row keeps the content
    /// hash and revision and no file is written.
    MarkAvailable {
        relative_path: String,
        content_hash: String,
        last_seen_revision: String,
    },
    /// Refresh the metadata of a path the user freed, keeping it freed.
    ///
    /// Emitted when the owner publishes a new version of a freed path: the row
    /// must track the current content hash and revision so a later restore
    /// fetches the right version, and it must not become
    /// [`Self::MarkAvailable`], which the selection re-materializes.
    MarkFreed {
        relative_path: String,
        content_hash: String,
        last_seen_revision: String,
    },
    /// Drop the projection row of a path that is no longer shared. Emitted
    /// instead of [`Self::Delete`] for a path with no local file behind it,
    /// so a selected-out path never produces a delete.
    Forget { relative_path: String },
}

/// An event yielded one-at-a-time by the streaming reconciler.
#[derive(Debug, Clone)]
pub enum ReconciliationEvent {
    Action(ReconciliationAction),
    Conflict(SyncConflict),
}

// ── Sort-merge reconciler ─────────────────────────────────────────────────────

/// Core sort-merge reconciliation iterator.
///
/// Yields [`ReconciliationEvent`]s lazily with O(1) per-step memory overhead.
/// See the [`crate::reconciler`] module docs for the sorted-input precondition.
///
/// The selection decides which manifest paths are materialized: a path the
/// local selection excludes produces [`ReconciliationAction::MarkAvailable`]
/// instead of a fetch, and a projection row with no local file produces
/// [`ReconciliationAction::Forget`] instead of a delete.
///
/// Construct via [`crate::reconciler::reconcile_sorted`].
pub struct SortMergeReconciler<
    T: Iterator<Item = MirrorEntry>,
    M: Iterator<Item = IncomingManifestEntry>,
> {
    tracked: std::iter::Peekable<T>,
    manifest: std::iter::Peekable<M>,
    local_extras: HashSet<String>,
    selection: SelectionMatcher,
    share_id: String,
    config: ReconcilerConfig,
    // Rename detection buffers: hash → list of pending paths/revisions.
    // Using Vec per hash handles the (rare but valid) case of multiple files
    // sharing the same content hash — each delete/create still gets matched.
    pending_deletes: HashMap<String, Vec<String>>, // hash → [from_path]
    pending_creates: HashMap<String, Vec<(String, String)>>, // hash → [(to_path, revision)]
    pending_total: usize, // total entries across both buffers (for limit check)
    deferred: VecDeque<ReconciliationEvent>,
}

impl<T, M> SortMergeReconciler<T, M>
where
    T: Iterator<Item = MirrorEntry>,
    M: Iterator<Item = IncomingManifestEntry>,
{
    pub(super) fn new(
        share_id: String,
        tracked: T,
        manifest: M,
        local_extras: HashSet<String>,
        selection: SelectionMatcher,
        config: ReconcilerConfig,
    ) -> Self {
        Self {
            tracked: tracked.peekable(),
            manifest: manifest.peekable(),
            local_extras,
            selection,
            share_id,
            config,
            pending_deletes: HashMap::new(),
            pending_creates: HashMap::new(),
            pending_total: 0,
            deferred: VecDeque::new(),
        }
    }

    /// Whether the local selection downloads `path`.
    fn selected(&self, path: &str) -> bool {
        self.selection.selects_rel(path, false)
    }

    /// Called when a tracked path is missing from the incoming manifest
    /// (owner removed or renamed the file).
    ///
    /// A row with no local file behind it is forgotten rather than deleted, so
    /// a path that was only ever available, or that the user freed, never
    /// produces a delete.
    fn push_delete(&mut self, entry: MirrorEntry) {
        if matches!(entry.path_kind, PathKind::Available | PathKind::Freed) {
            self.deferred
                .push_back(ReconciliationEvent::Action(ReconciliationAction::Forget {
                    relative_path: entry.relative_path,
                }));
            return;
        }
        let path = entry.relative_path;
        let content_hash = entry.content_hash;
        if !self.config.detect_renames {
            self.deferred
                .push_back(ReconciliationEvent::Action(ReconciliationAction::Delete {
                    relative_path: path,
                }));
            return;
        }

        if let Some(hash) = content_hash {
            // Check whether a pending Create arrived first (create < delete in sort order,
            // e.g. renaming "omega.jpg" → "alpha.jpg").
            if let Some(creates) = self.pending_creates.get_mut(&hash)
                && let Some((to_path, revision)) = creates.pop()
            {
                self.pending_total -= 1;
                if creates.is_empty() {
                    self.pending_creates.remove(&hash);
                }
                self.deferred.push_back(ReconciliationEvent::Action(
                    ReconciliationAction::Rename {
                        from_path: path,
                        to_path,
                        content_hash: hash,
                        last_seen_revision: revision,
                    },
                ));
                return;
            }

            // Buffer for potential match with a later Create, if space permits.
            if self.pending_total < self.config.rename_buffer_limit {
                self.pending_deletes.entry(hash).or_default().push(path);
                self.pending_total += 1;
                return;
            }
        }

        // No hash, or buffer full → emit plain Delete immediately.
        self.deferred
            .push_back(ReconciliationEvent::Action(ReconciliationAction::Delete {
                relative_path: path,
            }));
    }

    /// Called when a manifest path has no matching tracked entry
    /// (owner added or renamed a file).
    ///
    /// A path the selection excludes records its metadata and nothing else; it
    /// is never buffered for rename detection, because a rename would move a
    /// file the selection says not to materialize.
    fn push_create(&mut self, path: String, hash: String, revision: String) {
        // Local-extra conflicts are never buffered for rename detection —
        // they must surface as errors immediately.
        if self.local_extras.contains(&path) {
            self.deferred
                .push_back(ReconciliationEvent::Conflict(SyncConflict {
                    share_id: self.share_id.clone(),
                    relative_path: path.clone(),
                    kind: ConflictKind::IncomingSharedPathBlocked,
                    details: format!("Local-only file blocks incoming shared path: {}", path),
                }));
            return;
        }

        if !self.selected(&path) {
            self.deferred.push_back(ReconciliationEvent::Action(
                ReconciliationAction::MarkAvailable {
                    relative_path: path,
                    content_hash: hash,
                    last_seen_revision: revision,
                },
            ));
            return;
        }

        if !self.config.detect_renames {
            self.deferred
                .push_back(ReconciliationEvent::Action(ReconciliationAction::Create {
                    relative_path: path,
                    content_hash: hash,
                    last_seen_revision: revision,
                }));
            return;
        }

        // Check whether a pending Delete arrived first (delete < create in sort order,
        // e.g. renaming "delta.jpg" → "zeta.jpg").
        if let Some(deletes) = self.pending_deletes.get_mut(&hash)
            && let Some(from_path) = deletes.pop()
        {
            self.pending_total -= 1;
            if deletes.is_empty() {
                self.pending_deletes.remove(&hash);
            }
            self.deferred
                .push_back(ReconciliationEvent::Action(ReconciliationAction::Rename {
                    from_path,
                    to_path: path,
                    content_hash: hash,
                    last_seen_revision: revision,
                }));
            return;
        }

        // Buffer for potential match with a later Delete, if space permits.
        if self.pending_total < self.config.rename_buffer_limit {
            self.pending_creates
                .entry(hash)
                .or_default()
                .push((path, revision));
            self.pending_total += 1;
            return;
        }

        // Buffer full → emit plain Create immediately.
        self.deferred
            .push_back(ReconciliationEvent::Action(ReconciliationAction::Create {
                relative_path: path,
                content_hash: hash,
                last_seen_revision: revision,
            }));
    }

    /// Reconcile one path present on both sides.
    ///
    /// The selection decides between materializing and merely recording:
    /// a mirrored path the selection now excludes keeps its file and its row
    /// untouched, and an available path the selection now includes is fetched.
    fn reconcile_both(
        &mut self,
        tracked: MirrorEntry,
        incoming: IncomingManifestEntry,
    ) -> Option<ReconciliationEvent> {
        let selected = self.selected(&incoming.relative_path);
        let same_hash = tracked.content_hash.as_deref() == Some(incoming.content_hash.as_str());
        match (tracked.path_kind, selected) {
            // Already on disk and still selected: only a changed hash is work.
            (PathKind::Mirrored, true) if same_hash => None,
            (PathKind::Mirrored, true) => {
                Some(ReconciliationEvent::Action(ReconciliationAction::Update {
                    relative_path: incoming.relative_path,
                    old_content_hash: tracked.content_hash.unwrap_or_default(),
                    new_content_hash: incoming.content_hash,
                    last_seen_revision: incoming.last_seen_revision,
                }))
            }
            // Already on disk and now excluded: the file stays, the row stays.
            (PathKind::Mirrored, false) => None,
            // Not on disk and now selected: materialize it.
            (PathKind::Available, true) => {
                Some(ReconciliationEvent::Action(ReconciliationAction::Create {
                    relative_path: incoming.relative_path,
                    content_hash: incoming.content_hash,
                    last_seen_revision: incoming.last_seen_revision,
                }))
            }
            // Not on disk and still excluded: refresh the metadata only.
            (PathKind::Available, false) if same_hash => None,
            (PathKind::Available, false) => Some(ReconciliationEvent::Action(
                ReconciliationAction::MarkAvailable {
                    relative_path: incoming.relative_path,
                    content_hash: incoming.content_hash,
                    last_seen_revision: incoming.last_seen_revision,
                },
            )),
            // A row of an unknown kind carries no content to trust: treat it as
            // absent and let the selection decide.
            (PathKind::LocalExtra | PathKind::Unknown, true) => {
                Some(ReconciliationEvent::Action(ReconciliationAction::Create {
                    relative_path: incoming.relative_path,
                    content_hash: incoming.content_hash,
                    last_seen_revision: incoming.last_seen_revision,
                }))
            }
            (PathKind::LocalExtra | PathKind::Unknown, false) => Some(ReconciliationEvent::Action(
                ReconciliationAction::MarkAvailable {
                    relative_path: incoming.relative_path,
                    content_hash: incoming.content_hash,
                    last_seen_revision: incoming.last_seen_revision,
                },
            )),
            // Freed by the user: the selection does not matter, because freeing
            // is an explicit per-path action that outranks it. Only the
            // metadata moves, so a later restore fetches the current version.
            (PathKind::Freed, _) if same_hash => None,
            (PathKind::Freed, _) => Some(ReconciliationEvent::Action(
                ReconciliationAction::MarkFreed {
                    relative_path: incoming.relative_path,
                    content_hash: incoming.content_hash,
                    last_seen_revision: incoming.last_seen_revision,
                },
            )),
        }
    }

    /// Drains rename buffers after both iterators are exhausted.
    /// Unmatched entries are emitted as plain Delete / Create.
    fn flush_pending(&mut self) {
        for (_, paths) in self.pending_deletes.drain() {
            for path in paths {
                self.deferred.push_back(ReconciliationEvent::Action(
                    ReconciliationAction::Delete {
                        relative_path: path,
                    },
                ));
            }
        }
        for (hash, creates) in self.pending_creates.drain() {
            for (path, revision) in creates {
                self.deferred.push_back(ReconciliationEvent::Action(
                    ReconciliationAction::Create {
                        relative_path: path,
                        content_hash: hash.clone(),
                        last_seen_revision: revision,
                    },
                ));
            }
        }
        self.pending_total = 0;
    }
}

impl<T, M> Iterator for SortMergeReconciler<T, M>
where
    T: Iterator<Item = MirrorEntry>,
    M: Iterator<Item = IncomingManifestEntry>,
{
    type Item = ReconciliationEvent;

    fn next(&mut self) -> Option<ReconciliationEvent> {
        loop {
            // Always drain deferred events before advancing the merge.
            if let Some(ev) = self.deferred.pop_front() {
                return Some(ev);
            }

            let t_path = self.tracked.peek().map(|e| e.relative_path.clone());
            let m_path = self.manifest.peek().map(|e| e.relative_path.clone());

            match (t_path, m_path) {
                (Some(tp), Some(mp)) => match tp.cmp(&mp) {
                    Ordering::Equal => {
                        let t = self.tracked.next().unwrap();
                        let m = self.manifest.next().unwrap();
                        if let Some(event) = self.reconcile_both(t, m) {
                            return Some(event);
                        }
                        // Nothing to do for this path; continue loop.
                    }
                    Ordering::Less => {
                        // Tracked path sorts before the next manifest path → removed by owner.
                        let t = self.tracked.next().unwrap();
                        self.push_delete(t);
                    }
                    Ordering::Greater => {
                        // Manifest path sorts before the next tracked path → new from owner.
                        let m = self.manifest.next().unwrap();
                        self.push_create(m.relative_path, m.content_hash, m.last_seen_revision);
                    }
                },
                (Some(_), None) => {
                    // Manifest exhausted; drain remaining tracked as deletes.
                    let t = self.tracked.next().unwrap();
                    self.push_delete(t);
                }
                (None, Some(_)) => {
                    // Tracked exhausted; drain remaining manifest as creates.
                    let m = self.manifest.next().unwrap();
                    self.push_create(m.relative_path, m.content_hash, m.last_seen_revision);
                }
                (None, None) => {
                    // Both exhausted: flush rename buffers and stop.
                    self.flush_pending();
                    return self.deferred.pop_front();
                }
            }
        }
    }
}
