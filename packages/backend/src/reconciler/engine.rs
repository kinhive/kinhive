use super::ReconcilerConfig;
use crate::mirror_state::{ConflictKind, MirrorEntry, SyncConflict};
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
/// Construct via [`crate::reconciler::reconcile_sorted`].
pub struct SortMergeReconciler<
    T: Iterator<Item = MirrorEntry>,
    M: Iterator<Item = IncomingManifestEntry>,
> {
    tracked: std::iter::Peekable<T>,
    manifest: std::iter::Peekable<M>,
    local_extras: HashSet<String>,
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
        config: ReconcilerConfig,
    ) -> Self {
        Self {
            tracked: tracked.peekable(),
            manifest: manifest.peekable(),
            local_extras,
            share_id,
            config,
            pending_deletes: HashMap::new(),
            pending_creates: HashMap::new(),
            pending_total: 0,
            deferred: VecDeque::new(),
        }
    }

    /// Called when a tracked path is missing from the incoming manifest
    /// (owner removed or renamed the file).
    fn push_delete(&mut self, path: String, content_hash: Option<String>) {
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
                        if t.content_hash.as_deref() != Some(m.content_hash.as_str()) {
                            return Some(ReconciliationEvent::Action(
                                ReconciliationAction::Update {
                                    relative_path: tp,
                                    old_content_hash: t.content_hash.unwrap_or_default(),
                                    new_content_hash: m.content_hash,
                                    last_seen_revision: m.last_seen_revision,
                                },
                            ));
                        }
                        // Same path and same hash: no action needed; continue loop.
                    }
                    Ordering::Less => {
                        // Tracked path sorts before the next manifest path → removed by owner.
                        let t = self.tracked.next().unwrap();
                        self.push_delete(t.relative_path, t.content_hash);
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
                    self.push_delete(t.relative_path, t.content_hash);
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
