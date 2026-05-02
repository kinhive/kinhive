//! Memory budget tests for core backend components.
//!
//! These tests verify that key operations stay within defined memory budgets
//! as dataset sizes grow. All tests are `#[ignore]`-d and Linux-only.
//!
//! Run with: `cargo test --manifest-path packages/backend/Cargo.toml -- --ignored memory_budget`

#![cfg(target_os = "linux")]

#[path = "common/rss.rs"]
mod rss;

use backend_rs::mirror_state::{MirrorEntry, MirrorStateStore, PathKind};
use backend_rs::reconciler::{IncomingManifestEntry, ReconcilerConfig, ReconciliationInput};

use rss::RssSampler;
use tempfile::TempDir;

// ── Budget constants ────────────────────────────────────────────────────────
// These are initial conservative budgets. After baseline measurements,
// tighten them. 15% tolerance is built into the values.

/// Max peak RSS for reconciler with 10k rename-heavy files (KB).
const RECONCILER_10K_RENAME_BUDGET_KB: u64 = 150_000; // 150 MB

/// Max RSS growth for mirror_state cursor pagination over 100k entries (KB).
const MIRROR_CURSOR_100K_GROWTH_KB: u64 = 20_000; // 20 MB growth

/// Max RSS growth for reconciler from-cursor with 10k entries (KB).
const RECONCILER_CURSOR_10K_GROWTH_KB: u64 = 30_000; // 30 MB growth

// ── Fixture helpers ──────────────────────────────────────────────────────────

fn make_mirror_entries(share_id: &str, count: usize) -> Vec<MirrorEntry> {
    (0..count)
        .map(|i| MirrorEntry {
            share_id: share_id.to_string(),
            relative_path: format!("file_{:06}.txt", i),
            path_kind: PathKind::Mirrored,
            content_hash: Some(format!("hash_v1_{:06}", i)),
            last_seen_revision: Some(format!("rev_{:06}", i)),
        })
        .collect()
}

fn make_manifest_unchanged(count: usize) -> Vec<IncomingManifestEntry> {
    (0..count)
        .map(|i| IncomingManifestEntry {
            relative_path: format!("file_{:06}.txt", i),
            content_hash: format!("hash_v1_{:06}", i),
            last_seen_revision: format!("rev_{:06}", i),
        })
        .collect()
}

fn make_manifest_with_renames(
    total: usize,
    rename_fraction: f64,
) -> (Vec<MirrorEntry>, Vec<IncomingManifestEntry>) {
    let rename_count = (total as f64 * rename_fraction) as usize;
    let unchanged_count = total - rename_count;
    let share_id = "test_share";

    let mut tracked = Vec::with_capacity(total);
    let mut incoming = Vec::with_capacity(total);

    // Unchanged files
    for i in 0..unchanged_count {
        tracked.push(MirrorEntry {
            share_id: share_id.to_string(),
            relative_path: format!("file_{:06}.txt", i),
            path_kind: PathKind::Mirrored,
            content_hash: Some(format!("hash_{:06}", i)),
            last_seen_revision: Some(format!("rev_{:06}", i)),
        });
        incoming.push(IncomingManifestEntry {
            relative_path: format!("file_{:06}.txt", i),
            content_hash: format!("hash_{:06}", i),
            last_seen_revision: format!("rev_{:06}", i),
        });
    }

    // Renamed files: old name in tracked, new name in incoming, same hash
    for i in 0..rename_count {
        let idx = unchanged_count + i;
        tracked.push(MirrorEntry {
            share_id: share_id.to_string(),
            relative_path: format!("old_{:06}.txt", idx),
            path_kind: PathKind::Mirrored,
            content_hash: Some(format!("hash_{:06}", idx)),
            last_seen_revision: Some(format!("rev_{:06}", idx)),
        });
        incoming.push(IncomingManifestEntry {
            relative_path: format!("new_{:06}.txt", idx),
            content_hash: format!("hash_{:06}", idx),
            last_seen_revision: format!("rev_{:06}", idx),
        });
    }

    // Sort both by relative_path for sort-merge reconciler
    tracked.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    incoming.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    (tracked, incoming)
}

// ── Tests ────────────────────────────────────────────────────────────────────

/// Reconciler with 10k files, 20% renames: peak RSS must stay under budget.
#[tokio::test]
#[ignore]
async fn memory_budget_reconciler_rename_heavy() {
    let (tracked, incoming) = make_manifest_with_renames(10_000, 0.20);

    let mut sampler = RssSampler::new();

    let input = ReconciliationInput {
        share_id: "test_share".to_string(),
        current_tracked_entries: tracked,
        incoming_manifest: incoming,
        known_local_extras: vec![],
    };

    let plan = backend_rs::reconciler::plan_reconciliation_with_config(
        input,
        ReconcilerConfig {
            detect_renames: true,
            rename_buffer_limit: usize::MAX,
        },
    );

    sampler.sample("after_reconcile");

    // Verify reconciliation produced results (sanity check)
    assert!(
        !plan.actions.is_empty(),
        "reconciliation should produce actions"
    );

    sampler.assert_peak_under(RECONCILER_10K_RENAME_BUDGET_KB);
}

/// Reconciler with low_memory config: rename buffer is bounded.
#[tokio::test]
#[ignore]
async fn memory_budget_reconciler_low_memory_bounded() {
    let (tracked, incoming) = make_manifest_with_renames(10_000, 0.20);

    let mut sampler = RssSampler::new();

    let input = ReconciliationInput {
        share_id: "test_share".to_string(),
        current_tracked_entries: tracked,
        incoming_manifest: incoming,
        known_local_extras: vec![],
    };

    let plan = backend_rs::reconciler::plan_reconciliation_with_config(
        input,
        ReconcilerConfig::low_memory(),
    );

    sampler.sample("after_reconcile_low_memory");

    assert!(
        !plan.actions.is_empty(),
        "reconciliation should produce actions"
    );

    // Low-memory config should use less than the full budget
    sampler.assert_peak_under(RECONCILER_10K_RENAME_BUDGET_KB);
}

/// Mirror state cursor pagination over 100k entries: growth must stay flat.
#[tokio::test]
#[ignore]
async fn memory_budget_mirror_cursor_flat() {
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("mirror.db");
    let store = MirrorStateStore::load(db_path).await.unwrap();

    let share_id = "test_share";

    // Insert 100k entries
    for i in 0..100_000u64 {
        store
            .upsert_entry(
                share_id,
                &format!("file_{:06}.txt", i),
                PathKind::Mirrored,
                Some(&format!("hash_{:06}", i)),
                Some(&format!("rev_{:06}", i)),
            )
            .await
            .unwrap();
    }

    let mut sampler = RssSampler::new();

    // Iterate all entries using cursor pagination (page size: 1000)
    let mut cursor = store.mirrored_entries_cursor(share_id, 1000).unwrap();
    let mut entry_count = 0u64;
    loop {
        match cursor.next_entry() {
            Ok(Some(_entry)) => {
                entry_count += 1;
                // Sample every 10k entries
                if entry_count % 10_000 == 0 {
                    sampler.sample(&format!("after_{}_entries", entry_count));
                }
            }
            Ok(None) => break,
            Err(e) => panic!("cursor error: {}", e),
        }
    }

    sampler.sample("after_full_iteration");
    assert_eq!(entry_count, 100_000);

    sampler.assert_growth_under(MIRROR_CURSOR_100K_GROWTH_KB);
}

/// Reconciler via cursor (plan_reconciliation_from_cursor): growth bounded.
#[tokio::test]
#[ignore]
async fn memory_budget_reconciler_cursor_growth() {
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("mirror.db");
    let store = MirrorStateStore::load(db_path).await.unwrap();

    let share_id = "test_share";

    // Insert 10k tracked entries into mirror state
    for i in 0..10_000u64 {
        store
            .upsert_entry(
                share_id,
                &format!("file_{:06}.txt", i),
                PathKind::Mirrored,
                Some(&format!("hash_v1_{:06}", i)),
                Some(&format!("rev_{:06}", i)),
            )
            .await
            .unwrap();
    }

    // Build incoming manifest with 20% updates (different hashes)
    let mut incoming: Vec<IncomingManifestEntry> = (0..10_000)
        .map(|i| {
            let hash = if i < 2_000 {
                format!("hash_v2_{:06}", i) // 20% updated
            } else {
                format!("hash_v1_{:06}", i) // 80% unchanged
            };
            IncomingManifestEntry {
                relative_path: format!("file_{:06}.txt", i),
                content_hash: hash,
                last_seen_revision: format!("rev_{:06}", i),
            }
        })
        .collect();
    incoming.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    let mut sampler = RssSampler::new();

    let cursor = store.mirrored_entries_cursor(share_id, 1000).unwrap();
    let plan = backend_rs::reconciler::plan_reconciliation_from_cursor(
        share_id.to_string(),
        cursor,
        incoming.into_iter(),
        std::collections::HashSet::new(),
    )
    .unwrap();

    sampler.sample("after_cursor_reconcile");

    // Should produce update actions for the 20% changed entries
    assert!(!plan.actions.is_empty(), "should have update actions");

    sampler.assert_growth_under(RECONCILER_CURSOR_10K_GROWTH_KB);
}
