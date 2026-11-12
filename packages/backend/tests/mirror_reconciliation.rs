//! Integration tests for mirror reconciliation with two-node scenarios
//!
//! These tests verify that the reconciliation planner correctly handles:
//! - Owner edits that should sync to reader
//! - Reader local extras that block incoming shared paths
//! - Proper conflict detection and recording

use kinhive_backend::fs::ignore_patterns::SelectionMatcher;
use kinhive_backend::mirror_state::{ConflictKind, MirrorEntry, PathKind};
use kinhive_backend::reconciler::{
    IncomingManifestEntry, ReconciliationAction, ReconciliationInput, plan_reconciliation,
};

// ── Mirror Reconciliation Integration Tests ───────────────────────────────────
/// Spec: specs/sync-reconciliation.md § "Reconciliation (LWW Conflict Resolution)"
#[test]
fn reconciler_handles_owner_adds_new_file() {
    // Scenario: Owner adds a new file, Bob doesn't have it yet
    // Expected: Reconciler plans a Create action

    let input = ReconciliationInput {
        share_id: "alice_share".to_string(),
        current_tracked_entries: vec![],
        incoming_manifest: vec![IncomingManifestEntry {
            relative_path: "photos/vacation.jpg".to_string(),
            content_hash: "hash_vacation_v1".to_string(),
            last_seen_revision: "alice_rev_1".to_string(),
        }],
        known_local_extras: vec![],
        selection: SelectionMatcher::empty(),
    };

    let plan = plan_reconciliation(input);

    assert_eq!(plan.actions.len(), 1, "should have one Create action");
    assert_eq!(plan.new_conflicts.len(), 0, "should have no conflicts");

    match &plan.actions[0] {
        ReconciliationAction::Create {
            relative_path,
            content_hash,
            last_seen_revision,
        } => {
            assert_eq!(relative_path, "photos/vacation.jpg");
            assert_eq!(content_hash, "hash_vacation_v1");
            assert_eq!(last_seen_revision, "alice_rev_1");
        }
        _ => panic!("expected Create action"),
    }
}

/// Spec: specs/sync-reconciliation.md § "Reconciliation (LWW Conflict Resolution)"
#[test]
fn reconciler_handles_owner_edits_file() {
    // Scenario: Owner edits file content (hash changed)
    // Expected: Reconciler plans an Update action

    let input = ReconciliationInput {
        share_id: "alice_share".to_string(),
        current_tracked_entries: vec![MirrorEntry {
            share_id: "alice_share".to_string(),
            relative_path: "photos/vacation.jpg".to_string(),
            path_kind: PathKind::Mirrored,
            content_hash: Some("hash_vacation_v1".to_string()),
            last_seen_revision: Some("alice_rev_1".to_string()),
        }],
        incoming_manifest: vec![IncomingManifestEntry {
            relative_path: "photos/vacation.jpg".to_string(),
            content_hash: "hash_vacation_v2".to_string(),
            last_seen_revision: "alice_rev_2".to_string(),
        }],
        known_local_extras: vec![],
        selection: SelectionMatcher::empty(),
    };

    let plan = plan_reconciliation(input);

    assert_eq!(plan.actions.len(), 1, "should have one Update action");
    assert_eq!(plan.new_conflicts.len(), 0, "should have no conflicts");

    match &plan.actions[0] {
        ReconciliationAction::Update {
            relative_path,
            old_content_hash,
            new_content_hash,
            last_seen_revision,
        } => {
            assert_eq!(relative_path, "photos/vacation.jpg");
            assert_eq!(old_content_hash, "hash_vacation_v1");
            assert_eq!(new_content_hash, "hash_vacation_v2");
            assert_eq!(last_seen_revision, "alice_rev_2");
        }
        _ => panic!("expected Update action"),
    }
}

/// Spec: specs/sync-reconciliation.md § "Reconciliation (LWW Conflict Resolution)"
#[test]
fn reconciler_handles_owner_deletes_file() {
    // Scenario: Owner deletes a shared file
    // Expected: Reconciler plans a Delete action

    let input = ReconciliationInput {
        share_id: "alice_share".to_string(),
        current_tracked_entries: vec![MirrorEntry {
            share_id: "alice_share".to_string(),
            relative_path: "photos/old_photo.jpg".to_string(),
            path_kind: PathKind::Mirrored,
            content_hash: Some("hash_old".to_string()),
            last_seen_revision: Some("alice_rev_5".to_string()),
        }],
        incoming_manifest: vec![], // Owner no longer shares this file
        known_local_extras: vec![],
        selection: SelectionMatcher::empty(),
    };

    let plan = plan_reconciliation(input);

    assert_eq!(plan.actions.len(), 1, "should have one Delete action");
    assert_eq!(plan.new_conflicts.len(), 0, "should have no conflicts");

    match &plan.actions[0] {
        ReconciliationAction::Delete { relative_path } => {
            assert_eq!(relative_path, "photos/old_photo.jpg");
        }
        _ => panic!("expected Delete action"),
    }
}

/// Spec: specs/space-identity.md § "Local Mirror File Conflict Rule" [SPACE-001, SPACE-002, SPACE-003]
#[test]
fn reconciler_detects_collision_local_extra_blocks_incoming_file() {
    // Scenario: Bob has a local-only file "personal_notes.txt"
    //          Owner later adds a shared file also named "personal_notes.txt"
    // Expected: Reconciler records a conflict, does NOT plan a Create action

    let input = ReconciliationInput {
        share_id: "alice_share".to_string(),
        current_tracked_entries: vec![],
        incoming_manifest: vec![IncomingManifestEntry {
            relative_path: "personal_notes.txt".to_string(),
            content_hash: "hash_alice_notes".to_string(),
            last_seen_revision: "alice_rev_1".to_string(),
        }],
        known_local_extras: vec!["personal_notes.txt".to_string()],
        selection: SelectionMatcher::empty(),
    };

    let plan = plan_reconciliation(input);

    assert_eq!(
        plan.actions.len(),
        0,
        "should NOT plan any actions when path is blocked"
    );
    assert_eq!(plan.new_conflicts.len(), 1, "should record one conflict");
    assert_eq!(
        plan.new_conflicts[0].kind,
        ConflictKind::IncomingSharedPathBlocked
    );
    assert_eq!(plan.new_conflicts[0].relative_path, "personal_notes.txt");
    assert!(
        plan.new_conflicts[0].details.contains("personal_notes.txt"),
        "conflict details should mention the blocked path"
    );
}

/// Spec: specs/space-identity.md § "Local Mirror File Conflict Rule" [SPACE-001]
#[test]
fn reconciler_preserves_reader_local_extras() {
    // Scenario: Bob has multiple local-only files that aren't in owner's manifest
    //          Owner has some shared files
    // Expected: Reconciler does NOT touch local extras, plans Create for shared files only

    let input = ReconciliationInput {
        share_id: "alice_share".to_string(),
        current_tracked_entries: vec![],
        incoming_manifest: vec![IncomingManifestEntry {
            relative_path: "shared_photo.jpg".to_string(),
            content_hash: "hash_photo".to_string(),
            last_seen_revision: "rev_1".to_string(),
        }],
        known_local_extras: vec![
            "bob_ideas.txt".to_string(),
            "bob_drafts/sketch.jpg".to_string(),
        ],
        selection: SelectionMatcher::empty(),
    };

    let plan = plan_reconciliation(input);

    // Should only plan Create for the shared photo
    assert_eq!(plan.actions.len(), 1, "should have exactly one action");
    assert_eq!(plan.new_conflicts.len(), 0, "should have no conflicts");

    match &plan.actions[0] {
        ReconciliationAction::Create { relative_path, .. } => {
            assert_eq!(relative_path, "shared_photo.jpg");
        }
        _ => panic!("expected Create action for shared_photo.jpg"),
    }
}

/// Spec: specs/sync-reconciliation.md § "Reconciliation (LWW Conflict Resolution)"
#[test]
fn reconciler_handles_complex_multifile_scenario() {
    // Complex scenario combining multiple operations:
    // - Some files unchanged (still in manifest, same hash)
    // - Some files updated (hash changed)
    // - Some files deleted by owner (were tracked, not in manifest)
    // - New files added by owner
    // - Conflicts from local-only extras

    let input = ReconciliationInput {
        share_id: "alice_share".to_string(),
        current_tracked_entries: vec![
            // File 1: unchanged
            MirrorEntry {
                share_id: "alice_share".to_string(),
                relative_path: "docs/report.pdf".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash_report_v1".to_string()),
                last_seen_revision: Some("rev_10".to_string()),
            },
            // File 2: will be updated
            MirrorEntry {
                share_id: "alice_share".to_string(),
                relative_path: "photos/beach.jpg".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash_beach_old".to_string()),
                last_seen_revision: Some("rev_5".to_string()),
            },
            // File 3: will be deleted by owner
            MirrorEntry {
                share_id: "alice_share".to_string(),
                relative_path: "archive/old_backup.zip".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash_backup".to_string()),
                last_seen_revision: Some("rev_1".to_string()),
            },
        ],
        incoming_manifest: vec![
            // File 1: unchanged
            IncomingManifestEntry {
                relative_path: "docs/report.pdf".to_string(),
                content_hash: "hash_report_v1".to_string(),
                last_seen_revision: "rev_10".to_string(),
            },
            // File 2: updated
            IncomingManifestEntry {
                relative_path: "photos/beach.jpg".to_string(),
                content_hash: "hash_beach_new".to_string(),
                last_seen_revision: "rev_11".to_string(),
            },
            // File 4: new file from owner
            IncomingManifestEntry {
                relative_path: "photos/sunset.jpg".to_string(),
                content_hash: "hash_sunset".to_string(),
                last_seen_revision: "rev_8".to_string(),
            },
            // File 5: blocked by Bob's local extra
            IncomingManifestEntry {
                relative_path: "myconfig.txt".to_string(),
                content_hash: "hash_config".to_string(),
                last_seen_revision: "rev_3".to_string(),
            },
        ],
        known_local_extras: vec![
            "myconfig.txt".to_string(),
            "bob_personal_notes.txt".to_string(),
        ],
        selection: SelectionMatcher::empty(),
    };

    let plan = plan_reconciliation(input);

    // Expected actions: 1 update, 1 delete, 1 create (3 total, exclude blocked file)
    assert_eq!(
        plan.actions.len(),
        3,
        "should have: 1 update, 1 delete, 1 create for new unblocked file"
    );
    assert_eq!(
        plan.new_conflicts.len(),
        1,
        "should have 1 conflict for blocked file"
    );

    // Verify the conflict
    assert_eq!(
        plan.new_conflicts[0].relative_path, "myconfig.txt",
        "conflict should be for myconfig.txt"
    );
    assert_eq!(
        plan.new_conflicts[0].kind,
        ConflictKind::IncomingSharedPathBlocked
    );

    // Verify actions contain expected operations
    let has_update = plan.actions.iter().any(|a| {
        matches!(a, ReconciliationAction::Update { relative_path, .. } if relative_path == "photos/beach.jpg")
    });
    let has_delete = plan.actions.iter().any(|a| {
        matches!(a, ReconciliationAction::Delete { relative_path } if relative_path == "archive/old_backup.zip")
    });
    let has_create = plan.actions.iter().any(|a| {
        matches!(a, ReconciliationAction::Create { relative_path, .. } if relative_path == "photos/sunset.jpg")
    });

    assert!(has_update, "should have Update action for beach.jpg");
    assert!(has_delete, "should have Delete action for old_backup.zip");
    assert!(has_create, "should have Create action for sunset.jpg");

    // Verify no action for bob_personal_notes.txt (local extra, never mentioned)
    let mentions_bob_extra = plan.actions.iter().any(|a| {
        let path = match a {
            ReconciliationAction::Create { relative_path, .. }
            | ReconciliationAction::Update { relative_path, .. }
            | ReconciliationAction::Delete { relative_path }
            | ReconciliationAction::Rename {
                to_path: relative_path,
                ..
            } => relative_path,
            _ => return false,
        };
        path == "bob_personal_notes.txt"
    });
    assert!(
        !mentions_bob_extra,
        "should never touch bob_personal_notes.txt local extra"
    );
}

/// Spec: specs/space-identity.md § "Local Mirror File Conflict Rule" [SPACE-003]
#[test]
fn reconciler_multiple_collisions() {
    // Edge case: Bob has multiple local-only files that collide with multiple incoming files

    let input = ReconciliationInput {
        share_id: "alice_share".to_string(),
        current_tracked_entries: vec![],
        incoming_manifest: vec![
            IncomingManifestEntry {
                relative_path: "config.json".to_string(),
                content_hash: "hash_config".to_string(),
                last_seen_revision: "rev_1".to_string(),
            },
            IncomingManifestEntry {
                relative_path: "settings.toml".to_string(),
                content_hash: "hash_settings".to_string(),
                last_seen_revision: "rev_1".to_string(),
            },
            IncomingManifestEntry {
                relative_path: "data/shared.csv".to_string(),
                content_hash: "hash_csv".to_string(),
                last_seen_revision: "rev_1".to_string(),
            },
        ],
        known_local_extras: vec!["config.json".to_string(), "settings.toml".to_string()],
        selection: SelectionMatcher::empty(),
    };

    let plan = plan_reconciliation(input);

    // Should have 1 Create (data/shared.csv is not blocked) and 2 Conflicts
    assert_eq!(
        plan.actions.len(),
        1,
        "should have one unblocked Create action"
    );
    assert_eq!(plan.new_conflicts.len(), 2, "should have two conflicts");

    // Verify Create is for unblocked file
    match &plan.actions[0] {
        ReconciliationAction::Create { relative_path, .. } => {
            assert_eq!(relative_path, "data/shared.csv");
        }
        _ => panic!("expected Create action"),
    }

    // Verify conflicts are for blocked files
    let conflicted_paths: Vec<_> = plan
        .new_conflicts
        .iter()
        .map(|c| c.relative_path.as_str())
        .collect();
    assert!(conflicted_paths.contains(&"config.json"));
    assert!(conflicted_paths.contains(&"settings.toml"));
}
