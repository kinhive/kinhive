use super::ReconcilerConfig;
use super::engine::{
    IncomingManifestEntry, ReconciliationAction, ReconciliationEvent, SortMergeReconciler,
};
use crate::mirror_state::{MirrorEntry, MirrorEntryCursor, SyncConflict};
use std::collections::HashSet;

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
/// For larger datasets use the streaming API [`crate::reconciler::reconcile_sorted`] with
/// SQL-ordered cursors to avoid loading all tracked entries into memory at once.
pub struct ReconciliationInput {
    pub share_id: String,
    pub current_tracked_entries: Vec<MirrorEntry>,
    pub incoming_manifest: Vec<IncomingManifestEntry>,
    /// Relative paths that belong to the reader and must never be overwritten.
    pub known_local_extras: Vec<String>,
}

// ── Public API ────────────────────────────────────────────────────────────────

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
    use crate::mirror_state::{ConflictKind, MirrorStateStore, PathKind};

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
