//! Memory budget tests for core backend components.
//!
//! These tests verify that key operations stay within defined memory budgets
//! as dataset sizes grow. All tests are `#[ignore]`-d and Linux-only.
//!
//! Run with: `cargo test --manifest-path packages/backend/Cargo.toml -- --ignored memory_budget`
//! The tests serialise themselves (`MEASUREMENT_LOCK`): `RssSampler` reads process-wide RSS,
//! so parallel test threads would count each other's allocations.

#![cfg(target_os = "linux")]

#[path = "common/rss.rs"]
mod rss;
#[path = "common/sqlite_seed.rs"]
mod sqlite_seed;

use kinhive_backend::mirror_state::{MirrorEntry, MirrorStateStore, PathKind};
use kinhive_backend::reconciler::{IncomingManifestEntry, ReconcilerConfig, ReconciliationInput};
use kinhive_backend::sync::{CompatEntry, NameMapIndex, NameMappingReason};

use rss::RssSampler;
use sqlite_seed::{
    batch_insert_mirror_entries, batch_insert_name_map, name_map_local_path, name_map_wire_path,
};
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

// ── Test isolation ──────────────────────────────────────────────────────────

/// `RssSampler` reads the process-wide `VmRSS`, so a sibling test running in
/// the same binary would land in this test's numbers. Every test here holds
/// this lock for its whole body (fixtures included, not just the measured
/// call) so growth reflects only the operation under test.
static MEASUREMENT_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn measure_lock() -> tokio::sync::MutexGuard<'static, ()> {
    MEASUREMENT_LOCK.lock().await
}

// ── Fixture helpers ──────────────────────────────────────────────────────────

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
///
/// Spec: specs/sync-reconciliation.md § "Reconciliation (LWW Conflict Resolution)"
#[tokio::test]
#[ignore]
async fn memory_budget_reconciler_rename_heavy() {
    let _measurement = measure_lock().await;
    let (tracked, incoming) = make_manifest_with_renames(10_000, 0.20);

    let mut sampler = RssSampler::new();

    let input = ReconciliationInput {
        share_id: "test_share".to_string(),
        current_tracked_entries: tracked,
        incoming_manifest: incoming,
        known_local_extras: vec![],
    };

    let plan = kinhive_backend::reconciler::plan_reconciliation_with_config(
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
///
/// Spec: specs/sync-reconciliation.md § "Reconciliation (LWW Conflict Resolution)"
#[tokio::test]
#[ignore]
async fn memory_budget_reconciler_low_memory_bounded() {
    let _measurement = measure_lock().await;
    let (tracked, incoming) = make_manifest_with_renames(10_000, 0.20);

    let mut sampler = RssSampler::new();

    let input = ReconciliationInput {
        share_id: "test_share".to_string(),
        current_tracked_entries: tracked,
        incoming_manifest: incoming,
        known_local_extras: vec![],
    };

    let plan = kinhive_backend::reconciler::plan_reconciliation_with_config(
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
///
/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
#[tokio::test]
#[ignore]
async fn memory_budget_mirror_cursor_flat() {
    let _measurement = measure_lock().await;
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("mirror.db");
    // Initialize schema once, then use a transaction for fast seeding.
    MirrorStateStore::load(db_path.clone()).await.unwrap();
    batch_insert_mirror_entries(&db_path, "test_share", 100_000, "hash");
    let store = MirrorStateStore::load(db_path).await.unwrap();

    let share_id = "test_share";

    let mut sampler = RssSampler::new();

    // Iterate all entries using cursor pagination (page size: 1000)
    let mut cursor = store.mirrored_entries_cursor(share_id, 1000).unwrap();
    let mut entry_count = 0u64;
    loop {
        match cursor.next_entry() {
            Ok(Some(_entry)) => {
                entry_count += 1;
                // Sample every 10k entries
                if entry_count.is_multiple_of(10_000) {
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
///
/// Spec: specs/sync-reconciliation.md § "Reconciliation (LWW Conflict Resolution)"
#[tokio::test]
#[ignore]
async fn memory_budget_reconciler_cursor_growth() {
    let _measurement = measure_lock().await;
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("mirror.db");
    // Initialize schema once, then use a transaction for fast seeding.
    MirrorStateStore::load(db_path.clone()).await.unwrap();
    batch_insert_mirror_entries(&db_path, "test_share", 10_000, "hash_v1");
    let store = MirrorStateStore::load(db_path).await.unwrap();

    let share_id = "test_share";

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
    let plan = kinhive_backend::reconciler::plan_reconciliation_from_cursor(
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

// ── BlobShareIndex Memory Budget ─────────────────────────────────────────────

/// Max RSS growth for BlobShareIndex with 100k entries (KB).
/// At ~100 bytes per entry (Tier 2 compact representation), 100k entries ≈ 10 MB.
/// Budget includes HashMap overhead, SmallVec per-entry cost, and the Vec<Hash>
/// used to hold 100k hashes during registration.
const BLOB_SHARE_INDEX_100K_GROWTH_KB: u64 = 40_000; // 40 MB growth

/// BlobShareIndex with 100k single-share entries: memory stays within budget.
///
/// Validates that the Tier 2 compact representation (fixed 32-byte ShareId +
/// SmallVec<[ShareId; 1]> + 16-shard RwLock) keeps memory usage bounded.
///
/// Spec: specs/sync-reconciliation.md § "Content Provider Registry"
#[tokio::test]
#[ignore]
async fn memory_budget_blob_share_index_100k() {
    let _measurement = measure_lock().await;
    use iroh_blobs::Hash;
    use kinhive_backend::blob_auth::BlobShareIndex;

    let index = BlobShareIndex::new();
    let share_id = "a".repeat(64); // 64-char hex ID

    let mut sampler = RssSampler::new();

    // Generate 100k distinct hashes and register them.
    let hashes: Vec<Hash> = (0u64..100_000)
        .map(|i| {
            let mut bytes = [0u8; 32];
            bytes[..8].copy_from_slice(&i.to_le_bytes());
            Hash::from_bytes(bytes)
        })
        .collect();

    sampler.sample("after_hash_generation");

    // Register in batches (mimics sync cycle behavior).
    for chunk in hashes.chunks(10_000) {
        index.register_batch(chunk, &share_id).await;
    }

    sampler.sample("after_100k_registration");

    // Verify the index is populated.
    let result = index.shares_for_hash(&hashes[0]).await;
    assert!(!result.is_empty(), "should find share for registered hash");

    sampler.assert_growth_under(BLOB_SHARE_INDEX_100K_GROWTH_KB);
}

/// BlobShareIndex replace_share with 100k entries: stale eviction works.
///
/// Validates that replace_share() atomically removes stale entries and
/// doesn't leak memory when the set of hashes changes between sync cycles.
///
/// Spec: specs/sync-reconciliation.md § "Content Provider Registry"
#[tokio::test]
#[ignore]
async fn memory_budget_blob_share_index_replace_no_leak() {
    let _measurement = measure_lock().await;
    use iroh_blobs::Hash;
    use kinhive_backend::blob_auth::BlobShareIndex;

    let index = BlobShareIndex::new();
    let share_id = "b".repeat(64);

    // Initial registration: 50k hashes.
    let hashes_v1: Vec<Hash> = (0u64..50_000)
        .map(|i| {
            let mut bytes = [0u8; 32];
            bytes[..8].copy_from_slice(&i.to_le_bytes());
            Hash::from_bytes(bytes)
        })
        .collect();
    index.replace_share(&share_id, &hashes_v1).await;

    let mut sampler = RssSampler::new();

    // Replace with different 50k hashes (simulates files deleted + new ones added).
    let hashes_v2: Vec<Hash> = (50_000u64..100_000)
        .map(|i| {
            let mut bytes = [0u8; 32];
            bytes[..8].copy_from_slice(&i.to_le_bytes());
            Hash::from_bytes(bytes)
        })
        .collect();

    index.replace_share(&share_id, &hashes_v2).await;
    sampler.sample("after_replace");

    // Old hashes should be evicted.
    let old_result = index.shares_for_hash(&hashes_v1[0]).await;
    assert!(old_result.is_empty(), "stale hash should be evicted");

    // New hashes should be present.
    let new_result = index.shares_for_hash(&hashes_v2[0]).await;
    assert!(!new_result.is_empty(), "new hash should be registered");

    // Memory should not have grown significantly (replaced, not accumulated).
    // 50k entries at ~100 bytes = ~5MB. Allow 15MB for overhead.
    sampler.assert_growth_under(15_000);
}

/// BlobShareIndex multi-share scenario: entry deduplication.
///
/// A hash shared across multiple shares should use SmallVec growth,
/// not duplicate the hash entry.
#[tokio::test]
#[ignore]
async fn memory_budget_blob_share_index_multi_share() {
    let _measurement = measure_lock().await;
    use iroh_blobs::Hash;
    use kinhive_backend::blob_auth::BlobShareIndex;

    let index = BlobShareIndex::new();

    // 10k hashes, each registered across 5 shares.
    let hashes: Vec<Hash> = (0u64..10_000)
        .map(|i| {
            let mut bytes = [0u8; 32];
            bytes[..8].copy_from_slice(&i.to_le_bytes());
            Hash::from_bytes(bytes)
        })
        .collect();

    let mut sampler = RssSampler::new();

    for share_idx in 0..5 {
        let share_id = format!("{:064x}", share_idx);
        index.register_batch(&hashes, &share_id).await;
    }

    sampler.sample("after_5_shares_registered");

    // Verify multi-share deduplication works.
    let result = index.shares_for_hash(&hashes[0]).await;
    assert_eq!(result.len(), 5, "hash should be in 5 shares");

    // 10k hashes × 5 shares = 50k entries. At ~132 bytes (32 hash + 5×32 ShareId + overhead)
    // ~6.6 MB. Allow 25 MB (includes Vec + HashMap overhead + SmallVec spill).
    sampler.assert_growth_under(25_000);
}

// ── Name Map (Story 71) Memory Budget ────────────────────────────────────────

/// Worst-case dataset: every tiny file needs a name-map alias (so the map
/// grows with file count, unlike identity names which are never recorded).
const NAME_MAP_TINY_FILES: u64 = 100_000;

/// Max RSS growth for a `NameMapIndex` over 100k tiny aliased names (KB).
/// Measured: ~25 MB (~256 bytes/file); budget adds ~20% for allocator variance.
const NAME_MAP_INDEX_100K_GROWTH_KB: u64 = 30_000; // 30 MB growth

/// Max RSS growth for the `MirrorStateStore` name-map cache primed with 100k
/// tiny aliased names (KB). Measured: ~27 MB (~275 bytes/file, rows included).
const NAME_MAP_CACHE_100K_GROWTH_KB: u64 = 32_000; // 32 MB growth

/// Batch-scoped `NameMapIndex` (Story 71) over 100k tiny aliased files: RAM
/// stays within budget.
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-008..010)
#[tokio::test]
#[ignore]
async fn memory_budget_name_map_index_many_tiny_files() {
    let _measurement = measure_lock().await;
    let rows: Vec<CompatEntry> = (0..NAME_MAP_TINY_FILES)
        .map(|i| CompatEntry {
            wire_path: name_map_wire_path(i).into_bytes(),
            local_path: Some(name_map_local_path(i).into_bytes()),
            reason: NameMappingReason::ForbiddenChar,
        })
        .collect();

    let mut sampler = RssSampler::new();

    let index = NameMapIndex::from_rows(rows);
    sampler.sample("after_index_build");

    let probe_wire = name_map_wire_path(3);
    let probe_local = name_map_local_path(3);
    assert_eq!(
        index.local_for_wire(probe_wire.as_bytes()),
        Some(probe_local.as_bytes())
    );

    let growth_kb = sampler.growth();
    eprintln!(
        "name_map index: {} tiny aliased files -> {} KB RSS growth ({} bytes/file)",
        NAME_MAP_TINY_FILES,
        growth_kb,
        growth_kb * 1024 / NAME_MAP_TINY_FILES
    );

    sampler.assert_growth_under(NAME_MAP_INDEX_100K_GROWTH_KB);
}

/// `MirrorStateStore` reverse name-map cache (Story 71) primed with 100k tiny
/// aliased files: RAM stays within budget and lookups keep working.
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-012)
#[tokio::test]
#[ignore]
async fn memory_budget_name_map_cache_prime_many_tiny_files() {
    let _measurement = measure_lock().await;
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("mirror.db");
    MirrorStateStore::load(db_path.clone()).await.unwrap();
    batch_insert_name_map(&db_path, "test_share", NAME_MAP_TINY_FILES);
    let store = MirrorStateStore::load(db_path).await.unwrap();

    let mut sampler = RssSampler::new();

    store.prime_name_map_cache("test_share").await.unwrap();
    sampler.sample("after_prime");

    let probe_local = name_map_local_path(3);
    assert_eq!(
        store.reverse_wire_path("test_share", probe_local.as_bytes()),
        Some(name_map_wire_path(3).into_bytes())
    );

    let growth_kb = sampler.growth();
    eprintln!(
        "name_map cache: {} tiny aliased files -> {} KB RSS growth ({} bytes/file)",
        NAME_MAP_TINY_FILES,
        growth_kb,
        growth_kb * 1024 / NAME_MAP_TINY_FILES
    );

    sampler.assert_growth_under(NAME_MAP_CACHE_100K_GROWTH_KB);
}
