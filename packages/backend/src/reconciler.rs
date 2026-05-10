//! Sort-merge reconciliation engine for mirror synchronization.
//!
//! # Algorithm
//!
//! Both the tracked-entry stream and the incoming manifest stream are consumed in
//! ascending path order (like a merge step in merge-sort). At each step only two
//! entries need to be in memory: the current head of each stream. This gives
//! O(1) per-step memory overhead regardless of dataset size.
//!
//! Rename detection keeps a bounded hash→path buffer; when the buffer is full
//! excess pairs degrade gracefully to plain Delete + Create without losing
//! correctness.
//!
//! # Bidirectional sync and conflict semantics
//!
//! When both peers hold **Write** capability, each runs a **watcher** (local→doc)
//! and a **read-sync** (doc→local). Iroh-docs resolves concurrent writes to the
//! same key with **last-writer-wins** (LWW) by timestamp; the losing peer's
//! version is silently overwritten on the next read-sync cycle.
//!
//! ## Known limitations
//!
//! - **Redundant first-cycle download**: The watcher does not update
//!   `mirror_state`, so the first read-sync after a local push sees no tracked
//!   entry and emits a `Create` for content that already exists on disk.
//!   The write is idempotent (same content) and self-corrects on the next cycle.
//!
//! - **Silent overwrites on true concurrent edits**: If both peers modify the
//!   same file within the same sync interval, LWW picks one version. The loser
//!   receives an `Update` action and their local change is replaced.
//!   A future version should track watcher-pushed paths and emit a
//!   `ConcurrentWrite` conflict instead of a plain `Update`.
//!
//! # Sorted-input precondition
//!
//! Both streams **must** yield items in ascending lexicographic order by
//! `relative_path`. The caller is responsible for this:
//!
//! - **SQLite tracked cursor**: query with `ORDER BY relative_path ASC`
//!   (see `MirrorStateStore::list_mirrored_entries_sorted`).
//! - **Iroh-docs manifest**: document keys are stored in sorted order; iterate
//!   using `Query::all()` or a range query.
//! - **In-memory Vec**: call `.sort_unstable_by(|a, b| a.relative_path.cmp(&b.relative_path))`
//!   before iterating.
//!
//! The convenience function [`plan_reconciliation`] handles sorting automatically.
//!
//! # Real-world performance characteristics
//!
//! | Operation              | Behaviour                                              |
//! |------------------------|--------------------------------------------------------|
//! | Bulk add               | Manifest >> tracked; drains manifest as Creates         |
//! | Bulk delete            | Tracked >> manifest; fast-forwards, emits Deletes      |
//! | Limited edits          | Mostly Equal compares, O(1) skip per unchanged file    |
//! | Batch rename           | Same-hash Delete+Create pairs → single Rename event    |
//! | Gradual file creation  | Repeated Update actions; no re-download of unchanged   |
//! | First-time large share | Tracked is empty; pure Create stream from manifest     |

use crate::mirror_state::{ConflictKind, MirrorEntry, MirrorEntryCursor, SyncConflict};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};

/// Configures memory and behaviour tradeoffs for the reconciliation engine.
///
/// Tune for your deployment context:
/// - **Desktop / server**: keep defaults, raise `rename_buffer_limit` if batch
///   renaming thousands of files is common.
/// - **Mobile / embedded**: call `ReconcilerConfig::low_memory()` to disable
///   rename detection and use the smallest possible buffers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReconcilerConfig {
    /// Detect batch renames by matching Delete/Create pairs with identical content hashes.
    ///
    /// When enabled, a file removed at path A and a new file at path B with the same
    /// content hash produce a single `Rename { from: A, to: B }` event instead of
    /// separate `Delete(A)` + `Create(B)`. This avoids re-downloading unchanged content.
    ///
    /// Cost: O(renamed_count) memory in the rename buffers (bounded by
    /// `rename_buffer_limit`). When the buffer is full, excess pairs degrade to plain
    /// Delete + Create actions — correctness is preserved, rename detection is not.
    pub detect_renames: bool,

    /// Maximum number of pending delete-or-create entries buffered for rename detection.
    ///
    /// Each buffered entry is approximately 200–400 bytes (path + hash string).
    /// When this limit is reached, further unmatched pairs are emitted immediately as
    /// plain Delete/Create actions.
    ///
    /// | Deployment         | Suggested value |
    /// |--------------------|----------------|
    /// | Mobile / embedded  | 0 – 500         |
    /// | Desktop default    | 10_000          |
    /// | Server / large NAS | 100_000+        |
    pub rename_buffer_limit: usize,
}

impl Default for ReconcilerConfig {
    fn default() -> Self {
        Self {
            detect_renames: true,
            rename_buffer_limit: 10_000,
        }
    }
}

impl ReconcilerConfig {
    /// Configuration tuned for memory-constrained environments (mobile, embedded).
    /// Disables rename detection; no extra buffers are allocated.
    pub fn low_memory() -> Self {
        Self {
            detect_renames: false,
            rename_buffer_limit: 0,
        }
    }
}

// ── Public data types ─────────────────────────────────────────────────────────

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

/// Collects all reconciliation output for callers that prefer a batch result.
///
/// Populated by [`plan_reconciliation`] and [`plan_reconciliation_with_config`].
#[derive(Debug, Clone, Default)]
pub struct ReconciliationPlan {
    pub actions: Vec<ReconciliationAction>,
    pub new_conflicts: Vec<SyncConflict>,
}

// ── Convenience input type (Vec-based, auto-sorted) ───────────────────────────

/// Input bundle for the convenience API [`plan_reconciliation`].
///
/// Entries are sorted in-place before reconciling; no pre-ordering required.
/// Appropriate for datasets up to roughly 50 k files.
/// For larger datasets use the streaming API [`reconcile_sorted`] with
/// SQL-ordered cursors to avoid loading all tracked entries into memory at once.
pub struct ReconciliationInput {
    pub share_id: String,
    pub current_tracked_entries: Vec<MirrorEntry>,
    pub incoming_manifest: Vec<IncomingManifestEntry>,
    /// Relative paths that belong to the reader and must never be overwritten.
    pub known_local_extras: Vec<String>,
}

// ── Sort-merge reconciler ─────────────────────────────────────────────────────

/// Core sort-merge reconciliation iterator.
///
/// Yields [`ReconciliationEvent`]s lazily with O(1) per-step memory overhead.
/// See the module-level docs for the sorted-input precondition.
///
/// Construct via [`reconcile_sorted`].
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
    fn new(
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

// ── Public API ────────────────────────────────────────────────────────────────

/// Streaming reconciliation for large or memory-constrained datasets.
///
/// Yields [`ReconciliationEvent`]s one-at-a-time with O(1) per-step memory
/// overhead. Both iterators **must** be pre-sorted in ascending order by
/// `relative_path` — see the module-level docs.
///
/// ```rust,ignore
/// let tracked = mirror_store.list_mirrored_entries_sorted(&share_id).await?;
/// let local_extras: HashSet<_> = mirror_store
///     .list_local_extra_paths(&share_id).await?
///     .into_iter().collect();
///
/// for event in reconcile_sorted(
///     ReconcilerConfig::default(),
///     share_id,
///     tracked.into_iter(),
///     iroh_manifest_iterator,   // already sorted — iroh-docs iterates keys in order
///     local_extras,
/// ) {
///     match event { ... }
/// }
/// ```
pub fn reconcile_sorted<T, M>(
    config: ReconcilerConfig,
    share_id: String,
    tracked: T,
    manifest: M,
    local_extras: HashSet<String>,
) -> impl Iterator<Item = ReconciliationEvent>
where
    T: Iterator<Item = MirrorEntry>,
    M: Iterator<Item = IncomingManifestEntry>,
{
    SortMergeReconciler::new(share_id, tracked, manifest, local_extras, config)
}

/// Convenience reconciliation that accepts unsorted Vecs, sorts them in memory,
/// and collects results into a [`ReconciliationPlan`].
///
/// Uses [`ReconcilerConfig::default`]. For explicit control use
/// [`plan_reconciliation_with_config`].
pub fn plan_reconciliation(input: ReconciliationInput) -> ReconciliationPlan {
    plan_reconciliation_with_config(input, ReconcilerConfig::default())
}

/// Like [`plan_reconciliation`] but with explicit configuration.
pub fn plan_reconciliation_with_config(
    input: ReconciliationInput,
    config: ReconcilerConfig,
) -> ReconciliationPlan {
    let ReconciliationInput {
        share_id,
        mut current_tracked_entries,
        mut incoming_manifest,
        known_local_extras,
    } = input;

    // sort_unstable_by is O(n log n) with no extra allocation beyond the existing
    // Vec capacity — suitable for the in-memory path up to ~50 k entries.
    // For multi-million-entry datasets use `reconcile_sorted` with SQL ORDER BY.
    current_tracked_entries.sort_unstable_by(|a, b| a.relative_path.cmp(&b.relative_path));
    incoming_manifest.sort_unstable_by(|a, b| a.relative_path.cmp(&b.relative_path));

    let local_extras: HashSet<String> = known_local_extras.into_iter().collect();

    let mut plan = ReconciliationPlan::default();
    for event in SortMergeReconciler::new(
        share_id,
        current_tracked_entries.into_iter(),
        incoming_manifest.into_iter(),
        local_extras,
        config,
    ) {
        match event {
            ReconciliationEvent::Action(a) => plan.actions.push(a),
            ReconciliationEvent::Conflict(c) => plan.new_conflicts.push(c),
        }
    }
    plan
}

/// Reconcile using a streaming SQLite cursor for tracked entries.
///
/// This is the large-dataset path: tracked metadata is consumed incrementally
/// via [`MirrorEntryCursor`] instead of loading all tracked rows in memory.
///
/// The `incoming_manifest` iterator must already be sorted by `relative_path`.
/// Use this with iroh-docs ordered queries.
pub fn plan_reconciliation_from_cursor_with_config<M>(
    share_id: String,
    mut tracked_cursor: MirrorEntryCursor,
    incoming_manifest: M,
    local_extras: HashSet<String>,
    config: ReconcilerConfig,
) -> anyhow::Result<ReconciliationPlan>
where
    M: Iterator<Item = IncomingManifestEntry>,
{
    let mut cursor_error: Option<anyhow::Error> = None;

    let tracked_iter = std::iter::from_fn(|| match tracked_cursor.next_entry() {
        Ok(next) => next,
        Err(err) => {
            cursor_error = Some(err);
            None
        }
    });

    let mut plan = ReconciliationPlan::default();
    for event in SortMergeReconciler::new(
        share_id,
        tracked_iter,
        incoming_manifest,
        local_extras,
        config,
    ) {
        match event {
            ReconciliationEvent::Action(a) => plan.actions.push(a),
            ReconciliationEvent::Conflict(c) => plan.new_conflicts.push(c),
        }
    }

    if let Some(err) = cursor_error {
        return Err(err);
    }

    Ok(plan)
}

/// Same as [`plan_reconciliation_from_cursor_with_config`] but with default config.
pub fn plan_reconciliation_from_cursor<M>(
    share_id: String,
    tracked_cursor: MirrorEntryCursor,
    incoming_manifest: M,
    local_extras: HashSet<String>,
) -> anyhow::Result<ReconciliationPlan>
where
    M: Iterator<Item = IncomingManifestEntry>,
{
    plan_reconciliation_from_cursor_with_config(
        share_id,
        tracked_cursor,
        incoming_manifest,
        local_extras,
        ReconcilerConfig::default(),
    )
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mirror_state::{MirrorStateStore, PathKind};

    fn make_tracked_entry(
        share_id: &str,
        path: &str,
        hash: Option<&str>,
        rev: Option<&str>,
    ) -> MirrorEntry {
        MirrorEntry {
            share_id: share_id.to_string(),
            relative_path: path.to_string(),
            path_kind: PathKind::Mirrored,
            content_hash: hash.map(|h| h.to_string()),
            last_seen_revision: rev.map(|r| r.to_string()),
        }
    }

    fn make_manifest_entry(path: &str, hash: &str, rev: &str) -> IncomingManifestEntry {
        IncomingManifestEntry {
            relative_path: path.to_string(),
            content_hash: hash.to_string(),
            last_seen_revision: rev.to_string(),
        }
    }

    // ── Correctness tests (all use low_memory() to test logic without rename
    //    buffering, then separate rename tests exercise that path) ──────────

    #[test]
    fn detects_collision_incoming_blocked_by_local_extra() {
        let input = ReconciliationInput {
            share_id: "share1".to_string(),
            current_tracked_entries: vec![],
            incoming_manifest: vec![make_manifest_entry("asd.qwe", "hash_owner_asd", "rev1")],
            known_local_extras: vec!["asd.qwe".to_string()],
        };
        let plan = plan_reconciliation(input);
        assert_eq!(plan.actions.len(), 0);
        assert_eq!(plan.new_conflicts.len(), 1);
        assert_eq!(
            plan.new_conflicts[0].kind,
            ConflictKind::IncomingSharedPathBlocked
        );
        assert_eq!(plan.new_conflicts[0].relative_path, "asd.qwe");
    }

    #[test]
    fn creates_new_shared_file_when_not_blocked() {
        let input = ReconciliationInput {
            share_id: "share1".to_string(),
            current_tracked_entries: vec![],
            incoming_manifest: vec![make_manifest_entry("file1.txt", "hash_file1", "rev1")],
            known_local_extras: vec![],
        };
        // Use low_memory so the Create is emitted immediately (no rename buffering)
        let plan = plan_reconciliation_with_config(input, ReconcilerConfig::low_memory());
        assert_eq!(plan.actions.len(), 1);
        assert_eq!(plan.new_conflicts.len(), 0);
        match &plan.actions[0] {
            ReconciliationAction::Create {
                relative_path,
                content_hash,
                last_seen_revision,
            } => {
                assert_eq!(relative_path, "file1.txt");
                assert_eq!(content_hash, "hash_file1");
                assert_eq!(last_seen_revision, "rev1");
            }
            _ => panic!("expected Create"),
        }
    }

    #[test]
    fn updates_existing_file_with_new_hash() {
        let input = ReconciliationInput {
            share_id: "share1".to_string(),
            current_tracked_entries: vec![make_tracked_entry(
                "share1",
                "file1.txt",
                Some("hash_old"),
                Some("rev1"),
            )],
            incoming_manifest: vec![make_manifest_entry("file1.txt", "hash_new", "rev2")],
            known_local_extras: vec![],
        };
        let plan = plan_reconciliation(input);
        assert_eq!(plan.actions.len(), 1);
        match &plan.actions[0] {
            ReconciliationAction::Update {
                relative_path,
                old_content_hash,
                new_content_hash,
                last_seen_revision,
            } => {
                assert_eq!(relative_path, "file1.txt");
                assert_eq!(old_content_hash, "hash_old");
                assert_eq!(new_content_hash, "hash_new");
                assert_eq!(last_seen_revision, "rev2");
            }
            _ => panic!("expected Update"),
        }
    }

    #[test]
    fn skips_unchanged_files() {
        let input = ReconciliationInput {
            share_id: "share1".to_string(),
            current_tracked_entries: vec![make_tracked_entry(
                "share1",
                "file1.txt",
                Some("hash_same"),
                Some("rev1"),
            )],
            incoming_manifest: vec![make_manifest_entry("file1.txt", "hash_same", "rev1")],
            known_local_extras: vec![],
        };
        let plan = plan_reconciliation(input);
        assert_eq!(plan.actions.len(), 0);
        assert_eq!(plan.new_conflicts.len(), 0);
    }

    #[test]
    fn deletes_files_owner_removed() {
        let input = ReconciliationInput {
            share_id: "share1".to_string(),
            current_tracked_entries: vec![make_tracked_entry(
                "share1",
                "file1.txt",
                Some("hash_old"),
                Some("rev1"),
            )],
            incoming_manifest: vec![],
            known_local_extras: vec![],
        };
        let plan = plan_reconciliation_with_config(input, ReconcilerConfig::low_memory());
        assert_eq!(plan.actions.len(), 1);
        match &plan.actions[0] {
            ReconciliationAction::Delete { relative_path } => {
                assert_eq!(relative_path, "file1.txt")
            }
            _ => panic!("expected Delete"),
        }
    }

    #[test]
    fn respects_local_extras_dont_touch_them() {
        let input = ReconciliationInput {
            share_id: "share1".to_string(),
            current_tracked_entries: vec![],
            incoming_manifest: vec![make_manifest_entry("shared.txt", "hash_shared", "rev1")],
            known_local_extras: vec!["bob_local.jpg".to_string()],
        };
        let plan = plan_reconciliation_with_config(input, ReconcilerConfig::low_memory());
        assert_eq!(plan.actions.len(), 1);
        assert_eq!(plan.new_conflicts.len(), 0);
        match &plan.actions[0] {
            ReconciliationAction::Create { relative_path, .. } => {
                assert_eq!(relative_path, "shared.txt")
            }
            _ => panic!("expected Create for shared.txt"),
        }
    }

    #[test]
    fn handles_complex_scenario() {
        let input = ReconciliationInput {
            share_id: "share1".to_string(),
            current_tracked_entries: vec![
                make_tracked_entry("share1", "unchanged.txt", Some("hash_u"), Some("rev1")),
                make_tracked_entry("share1", "updated.txt", Some("hash_old"), Some("rev1")),
                make_tracked_entry("share1", "deleted.txt", Some("hash_d"), Some("rev1")),
            ],
            incoming_manifest: vec![
                make_manifest_entry("blocked.txt", "hash_blocked", "rev1"),
                make_manifest_entry("new.txt", "hash_new_file", "rev1"),
                make_manifest_entry("unchanged.txt", "hash_u", "rev1"),
                make_manifest_entry("updated.txt", "hash_new", "rev2"),
            ],
            known_local_extras: vec!["blocked.txt".to_string()],
        };
        // low_memory disables rename detection so counts are exact
        let plan = plan_reconciliation_with_config(input, ReconcilerConfig::low_memory());

        assert_eq!(plan.actions.len(), 3, "create + update + delete");
        assert_eq!(plan.new_conflicts.len(), 1);

        assert!(plan.actions.iter().any(|a| matches!(
            a, ReconciliationAction::Create { relative_path, .. } if relative_path == "new.txt"
        )));
        assert!(plan.actions.iter().any(|a| matches!(
            a, ReconciliationAction::Update { relative_path, .. } if relative_path == "updated.txt"
        )));
        assert!(plan.actions.iter().any(|a| matches!(
            a, ReconciliationAction::Delete { relative_path } if relative_path == "deleted.txt"
        )));
        assert_eq!(plan.new_conflicts[0].relative_path, "blocked.txt");
    }

    // ── Rename detection ──────────────────────────────────────────────────

    /// "delta.jpg" → "zeta.jpg": delete sorts before create (d < z).
    #[test]
    fn rename_detected_when_delete_sorts_before_create() {
        let input = ReconciliationInput {
            share_id: "s1".to_string(),
            current_tracked_entries: vec![make_tracked_entry(
                "s1",
                "delta.jpg",
                Some("hash_x"),
                Some("rev1"),
            )],
            incoming_manifest: vec![make_manifest_entry("zeta.jpg", "hash_x", "rev2")],
            known_local_extras: vec![],
        };
        let plan = plan_reconciliation(input); // default config has detect_renames=true
        assert_eq!(plan.actions.len(), 1, "should collapse to one Rename");
        match &plan.actions[0] {
            ReconciliationAction::Rename {
                from_path,
                to_path,
                content_hash,
                last_seen_revision,
            } => {
                assert_eq!(from_path, "delta.jpg");
                assert_eq!(to_path, "zeta.jpg");
                assert_eq!(content_hash, "hash_x");
                assert_eq!(last_seen_revision, "rev2");
            }
            _ => panic!("expected Rename, got {:?}", plan.actions[0]),
        }
    }

    /// "omega.jpg" → "alpha.jpg": create sorts before delete (a < o).
    #[test]
    fn rename_detected_when_create_sorts_before_delete() {
        let input = ReconciliationInput {
            share_id: "s1".to_string(),
            current_tracked_entries: vec![make_tracked_entry(
                "s1",
                "omega.jpg",
                Some("hash_y"),
                Some("rev3"),
            )],
            incoming_manifest: vec![make_manifest_entry("alpha.jpg", "hash_y", "rev4")],
            known_local_extras: vec![],
        };
        let plan = plan_reconciliation(input);
        assert_eq!(plan.actions.len(), 1, "should collapse to one Rename");
        match &plan.actions[0] {
            ReconciliationAction::Rename {
                from_path, to_path, ..
            } => {
                assert_eq!(from_path, "omega.jpg");
                assert_eq!(to_path, "alpha.jpg");
            }
            _ => panic!("expected Rename, got {:?}", plan.actions[0]),
        }
    }

    /// With `low_memory()`, same-hash delete+create emit as separate events.
    #[test]
    fn rename_disabled_emits_separate_delete_and_create() {
        let input = ReconciliationInput {
            share_id: "s1".to_string(),
            current_tracked_entries: vec![make_tracked_entry(
                "s1",
                "delta.jpg",
                Some("hash_x"),
                Some("rev1"),
            )],
            incoming_manifest: vec![make_manifest_entry("zeta.jpg", "hash_x", "rev2")],
            known_local_extras: vec![],
        };
        let plan = plan_reconciliation_with_config(input, ReconcilerConfig::low_memory());
        assert_eq!(plan.actions.len(), 2);
        assert!(plan.actions.iter().any(|a| matches!(
            a, ReconciliationAction::Delete { relative_path } if relative_path == "delta.jpg"
        )));
        assert!(plan.actions.iter().any(|a| matches!(
            a, ReconciliationAction::Create { relative_path, .. } if relative_path == "zeta.jpg"
        )));
    }

    /// Buffer overflow: all 4 paths are still accounted for (no data loss).
    #[test]
    fn rename_buffer_overflow_preserves_all_paths() {
        // limit = 1 but two rename pairs → at least one pair falls back to Delete+Create
        let config = ReconcilerConfig {
            detect_renames: true,
            rename_buffer_limit: 1,
        };
        let input = ReconciliationInput {
            share_id: "s1".to_string(),
            current_tracked_entries: vec![
                make_tracked_entry("s1", "a1.jpg", Some("hash_a"), Some("r1")),
                make_tracked_entry("s1", "b1.jpg", Some("hash_b"), Some("r1")),
            ],
            incoming_manifest: vec![
                make_manifest_entry("c1.jpg", "hash_a", "r2"),
                make_manifest_entry("d1.jpg", "hash_b", "r2"),
            ],
            known_local_extras: vec![],
        };
        let plan = plan_reconciliation_with_config(input, config);

        let paths: std::collections::HashSet<_> = plan
            .actions
            .iter()
            .flat_map(|a| match a {
                ReconciliationAction::Rename {
                    from_path, to_path, ..
                } => vec![from_path.as_str(), to_path.as_str()],
                ReconciliationAction::Delete { relative_path }
                | ReconciliationAction::Create { relative_path, .. } => {
                    vec![relative_path.as_str()]
                }
                ReconciliationAction::Update { relative_path, .. } => vec![relative_path.as_str()],
            })
            .collect();

        assert!(paths.contains("a1.jpg"));
        assert!(paths.contains("b1.jpg"));
        assert!(paths.contains("c1.jpg"));
        assert!(paths.contains("d1.jpg"));
        assert_eq!(plan.new_conflicts.len(), 0);
    }

    #[tokio::test]
    async fn reconciles_from_sqlite_cursor_without_materializing_tracked_vec() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("mirror_state.sqlite3");

        let store = MirrorStateStore::load(db_path).await.expect("load store");

        // Existing mirrored state on reader.
        store
            .upsert_entry(
                "share-cursor",
                "a.txt",
                PathKind::Mirrored,
                Some("hash-a-v1"),
                Some("r1"),
            )
            .await
            .expect("upsert a");
        store
            .upsert_entry(
                "share-cursor",
                "b.txt",
                PathKind::Mirrored,
                Some("hash-b"),
                Some("r1"),
            )
            .await
            .expect("upsert b");

        // Local extra that should conflict if owner publishes same path.
        store
            .upsert_entry(
                "share-cursor",
                "blocked.txt",
                PathKind::LocalExtra,
                None,
                None,
            )
            .await
            .expect("upsert local extra");

        let cursor = store
            .mirrored_entries_cursor("share-cursor", 1)
            .expect("open cursor");

        // Sorted manifest from owner:
        // - a.txt changed -> Update
        // - c.txt new -> Create
        // - blocked.txt collides with local extra -> Conflict
        // - b.txt missing -> Delete
        let manifest = vec![
            make_manifest_entry("a.txt", "hash-a-v2", "r2"),
            make_manifest_entry("blocked.txt", "hash-blocked", "r1"),
            make_manifest_entry("c.txt", "hash-c", "r1"),
        ];
        let local_extras = ["blocked.txt".to_string()].into_iter().collect();

        let plan = plan_reconciliation_from_cursor_with_config(
            "share-cursor".to_string(),
            cursor,
            manifest.into_iter(),
            local_extras,
            ReconcilerConfig::low_memory(),
        )
        .expect("cursor reconciliation");

        assert_eq!(plan.new_conflicts.len(), 1);
        assert_eq!(plan.new_conflicts[0].relative_path, "blocked.txt");

        assert!(plan.actions.iter().any(|a| matches!(
            a,
            ReconciliationAction::Update {
                relative_path,
                old_content_hash,
                new_content_hash,
                ..
            } if relative_path == "a.txt" && old_content_hash == "hash-a-v1" && new_content_hash == "hash-a-v2"
        )));
        assert!(plan.actions.iter().any(|a| matches!(
            a,
            ReconciliationAction::Create {
                relative_path,
                content_hash,
                ..
            } if relative_path == "c.txt" && content_hash == "hash-c"
        )));
        assert!(plan.actions.iter().any(|a| matches!(
            a,
            ReconciliationAction::Delete { relative_path } if relative_path == "b.txt"
        )));
    }
}
