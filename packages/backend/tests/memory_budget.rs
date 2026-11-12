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
#[path = "common/support.rs"]
#[allow(dead_code)]
mod support;
#[path = "common/test_download_cluster.rs"]
mod test_download_cluster;

use std::time::Duration;

use bytes::Bytes;
use kinhive_backend::config::AppConfig;
use kinhive_backend::fs::ignore_patterns::SelectionMatcher;
use kinhive_backend::mirror_state::{MirrorEntry, MirrorStateStore, PathKind};
use kinhive_backend::reconciler::{IncomingManifestEntry, ReconcilerConfig, ReconciliationInput};
use kinhive_backend::sync::multi_source_download::fetch_blob_multi_source;
use kinhive_backend::sync::{CompatEntry, NameMapIndex, NameMappingReason};

use rss::RssSampler;
use sqlite_seed::{
    batch_append_events, batch_insert_mirror_entries, batch_insert_mirror_entries_with,
    batch_insert_name_map, batch_insert_trust_state_cache, name_map_local_path, name_map_wire_path,
    trust_granter_id,
};
use support::with_app_state;
use tempfile::TempDir;
use test_download_cluster::TestDownloadCluster;

// ── Budget constants ────────────────────────────────────────────────────────
// These are initial conservative budgets. After baseline measurements,
// tighten them. 15% tolerance is built into the values.

/// Max peak RSS for reconciler with 10k rename-heavy files (KiB).
const RECONCILER_10K_RENAME_BUDGET_KIB: u64 = 150 * 1024; // 150 MiB

/// Max RSS growth for mirror_state cursor pagination over 100k entries (KiB).
const MIRROR_CURSOR_100K_GROWTH_KIB: u64 = 20 * 1024; // 20 MiB growth

/// Max RSS growth for reconciler from-cursor with 10k entries (KiB).
const RECONCILER_CURSOR_10K_GROWTH_KIB: u64 = 30 * 1024; // 30 MiB growth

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
        selection: SelectionMatcher::empty(),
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

    sampler.assert_peak_under(RECONCILER_10K_RENAME_BUDGET_KIB);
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
        selection: SelectionMatcher::empty(),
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
    sampler.assert_peak_under(RECONCILER_10K_RENAME_BUDGET_KIB);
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

    sampler.assert_growth_under(MIRROR_CURSOR_100K_GROWTH_KIB);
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
        SelectionMatcher::empty(),
    )
    .unwrap();

    sampler.sample("after_cursor_reconcile");

    // Should produce update actions for the 20% changed entries
    assert!(!plan.actions.is_empty(), "should have update actions");

    sampler.assert_growth_under(RECONCILER_CURSOR_10K_GROWTH_KIB);
}

// ── BlobShareIndex Memory Budget ─────────────────────────────────────────────

/// Max RSS growth for BlobShareIndex with 100k entries (KiB).
/// At ~100 bytes per entry (Tier 2 compact representation), 100k entries ≈ 10 MiB.
/// Budget includes HashMap overhead, SmallVec per-entry cost, and the Vec<Hash>
/// used to hold 100k hashes during registration.
const BLOB_SHARE_INDEX_100K_GROWTH_KIB: u64 = 40 * 1024; // 40 MiB growth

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

    sampler.assert_growth_under(BLOB_SHARE_INDEX_100K_GROWTH_KIB);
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
    // 50k entries at ~100 bytes = ~5 MiB. Allow 15 MiB for overhead.
    sampler.assert_growth_under(15 * 1024);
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
    // ~6.6 MiB. Allow 25 MiB (includes Vec + HashMap overhead + SmallVec spill).
    sampler.assert_growth_under(25 * 1024);
}

// ── Name Map (Story 71) Memory Budget ────────────────────────────────────────

/// Worst-case dataset: every tiny file needs a name-map alias (so the map
/// grows with file count, unlike identity names which are never recorded).
const NAME_MAP_TINY_FILES: u64 = 100_000;

/// Max RSS growth for a `NameMapIndex` over 100k tiny aliased names (KiB).
/// Measured: ~25 MiB (~256 bytes/file); budget adds ~20% for allocator variance.
const NAME_MAP_INDEX_100K_GROWTH_KIB: u64 = 30 * 1024; // 30 MiB growth

/// Max RSS growth for the `MirrorStateStore` name-map cache primed with 100k
/// tiny aliased names (KiB). Measured: ~27 MiB (~275 bytes/file, rows included).
const NAME_MAP_CACHE_100K_GROWTH_KIB: u64 = 32 * 1024; // 32 MiB growth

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

    let growth_kib = sampler.growth();
    eprintln!(
        "name_map index: {} tiny aliased files -> {} KiB RSS growth ({} bytes/file)",
        NAME_MAP_TINY_FILES,
        growth_kib,
        growth_kib * 1024 / NAME_MAP_TINY_FILES
    );

    sampler.assert_growth_under(NAME_MAP_INDEX_100K_GROWTH_KIB);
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

    let growth_kib = sampler.growth();
    eprintln!(
        "name_map cache: {} tiny aliased files -> {} KiB RSS growth ({} bytes/file)",
        NAME_MAP_TINY_FILES,
        growth_kib,
        growth_kib * 1024 / NAME_MAP_TINY_FILES
    );

    sampler.assert_growth_under(NAME_MAP_CACHE_100K_GROWTH_KIB);
}

// ── C4 / C5 configurations (initiative #391) ─────────────────────────────────
//
// The budgets below are the C4 and C5 rows of initiative #391's configuration
// table. They sit far below the peaks the defects produced before the bounds
// landed (567 MiB for a 600 MiB blob, 795 MiB for 11 dead peers), so a regression
// that reinstates either vector fails here rather than on a live host.

/// Peak RSS for a node fetching and applying one blob of S ≤ 2 GB (KiB).
const C4_BLOB_FETCH_BUDGET_KIB: u64 = 256 * 1024; // 256 MiB

/// Peak RSS for a node with K ≤ 50 unreachable peers retrying (KiB).
const C5_UNREACHABLE_PEERS_BUDGET_KIB: u64 = 256 * 1024; // 256 MiB

/// Blob sizes the C4 test measures. The larger one is 8× the smaller, so a
/// fetch that materialises the blob shows up as an 8× difference in growth.
const C4_SMALL_BLOB_BYTES: usize = 32 * 1024 * 1024;
const C4_LARGE_BLOB_BYTES: usize = 256 * 1024 * 1024;

/// Growth the larger blob may add over the smaller one (KiB).
///
/// Streaming costs the same buffer at both sizes; the allowance covers
/// allocator and store bookkeeping, not the blob itself.
const C4_FLAT_GROWTH_ALLOWANCE_KIB: u64 = 32 * 1024; // 32 MiB

/// Unreachable peers the C5 test drives. The configuration bounds K at 50.
const C5_UNREACHABLE_PEERS: usize = 50;

/// Fetch cycles the C5 test runs against the unreachable peers.
const C5_FETCH_CYCLES: usize = 6;

/// Growth the later cycles may add over the first one (KiB).
///
/// Every peer is parked after its first failure, so cycles two onward dial
/// nobody and must add nothing. A fetcher that redialled them would grow with
/// the cycle count; this is the assertion that distinguishes a bound from a
/// slower leak.
const C5_FLAT_GROWTH_ALLOWANCE_KIB: u64 = 8 * 1024; // 8 MiB

/// A provider that cannot be reached fails fast, so the scenario of 50 dead
/// peers finishes inside the test's own budget.
fn c5_config() -> AppConfig {
    AppConfig {
        provider_connect_timeout: Duration::from_millis(150),
        content_fetch_timeout: Duration::from_secs(2),
        provider_failure_threshold: 1,
        ..AppConfig::default()
    }
}

/// Fetch a blob of `size` bytes into a consumer, apply it to a mirror root, and
/// return the RSS growth of the whole read-mirror path.
///
/// Measuring the fetch alone would miss the apply phase, which is the other
/// half of C4: an apply that reads the blob back into one buffer would still
/// peak with the blob.
async fn measure_blob_fetch_growth(size: usize) -> u64 {
    let cluster = TestDownloadCluster::start(2).await.expect("cluster");
    let space = "space-c4-blob-fetch";
    let consumer = &cluster.node(0).state;

    // A deterministic, incompressible-enough payload: iroh-blobs stores what it
    // is given, so a repeating pattern would not exercise the transfer path the
    // way a real file does.
    let payload: Vec<u8> = (0..size).map(|i| (i.wrapping_mul(31) >> 7) as u8).collect();
    let payload = Bytes::from(payload);
    let hash = cluster
        .ingest_blob_for(1, 0, space, payload.clone())
        .await
        .expect("ingest blob");
    // `ingest_blob_for` registers the provider and grants the reader's blob
    // access; the directional trust the fetcher filters on is separate.
    cluster
        .grant_trust(
            1,
            0,
            space,
            kinhive_backend::domain::trust_reducer::TrustCaps {
                can_discover: true,
                can_sync_from: true,
            },
        )
        .await
        .expect("grant trust");

    let mirror_root = tempfile::tempdir().expect("mirror root");

    let mut sampler = RssSampler::new();
    let (blob, was_remote) = fetch_blob_multi_source(consumer, space, &hash.to_string())
        .await
        .expect("fetch blob");
    sampler.sample("after_fetch");
    assert!(was_remote, "the blob must cross the network");
    assert_eq!(
        blob.size(),
        size as u64,
        "the source must be the whole blob"
    );

    // The apply phase is what turns the stored blob into the mirror's copy; it
    // must stream out of the store, not read the blob back into one buffer.
    // Reading a chunk blocks, so the write runs on the blocking pool exactly as
    // the apply batch runs it in production.
    let mirror = mirror_root.path().to_path_buf();
    let local = kinhive_backend::sync::LocalRelPath::from_wire(
        &kinhive_backend::sync::SafeRelativePath::parse(b"payload.bin").expect("wire path"),
    );
    tokio::task::spawn_blocking(move || {
        let root = kinhive_backend::sync::SafeRoot::new(&mirror).expect("safe root");
        let mut blob = blob;
        root.write_atomic_from_chunks(
            &local,
            &mut blob,
            kinhive_backend::sync::WriteMode::CreateNew,
        )
    })
    .await
    .expect("join apply")
    .expect("apply blob");
    sampler.sample("after_apply");

    assert_eq!(
        std::fs::metadata(mirror_root.path().join("payload.bin"))
            .expect("materialized file")
            .len(),
        size as u64,
        "the applied file must be complete"
    );

    let growth = sampler.growth();
    cluster.close().await;
    growth
}

/// C4: fetching a blob must not grow RSS with the blob's size.
///
/// The same fetch is measured at two sizes an order of magnitude apart. A
/// whole-blob materialisation makes the larger run's growth track the blob
/// (256 MiB blob → ~256 MiB growth); a streamed fetch reports comparable growth
/// at both sizes.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-010)
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn memory_budget_c4_blob_fetch_growth_is_flat_in_blob_size() {
    let _measurement = measure_lock().await;

    let small_growth = measure_blob_fetch_growth(C4_SMALL_BLOB_BYTES).await;
    let large_growth = measure_blob_fetch_growth(C4_LARGE_BLOB_BYTES).await;
    let extra = large_growth.saturating_sub(small_growth);

    eprintln!(
        "C4 blob fetch: {} MiB -> {} KiB growth; {} MiB -> {} KiB growth (extra {} KiB, allowance {} KiB)",
        C4_SMALL_BLOB_BYTES / (1024 * 1024),
        small_growth,
        C4_LARGE_BLOB_BYTES / (1024 * 1024),
        large_growth,
        extra,
        C4_FLAT_GROWTH_ALLOWANCE_KIB
    );

    assert!(
        extra <= C4_FLAT_GROWTH_ALLOWANCE_KIB,
        "RSS growth must be flat in blob size: {} MiB added {} KiB over {} MiB \
         (allowance {} KiB) — the fetch is materialising the blob",
        C4_LARGE_BLOB_BYTES / (1024 * 1024),
        extra,
        C4_SMALL_BLOB_BYTES / (1024 * 1024),
        C4_FLAT_GROWTH_ALLOWANCE_KIB
    );
    assert!(
        large_growth <= C4_BLOB_FETCH_BUDGET_KIB,
        "C4 budget exceeded: {} KiB growth (budget {} KiB)",
        large_growth,
        C4_BLOB_FETCH_BUDGET_KIB
    );
}

/// C5: a node with many unreachable peers must stay inside its budget.
///
/// Fifty providers are registered and trusted but have no endpoint. The first
/// cycle tries them and records a failure for each; the retry ledger parks them
/// all, so the later cycles must dial nobody — that is the bound, and it is
/// asserted directly against the download stats rather than inferred from RSS,
/// because a loopback dial to an absent endpoint fails too fast to show the
/// per-attempt cost the live host paid. Peak RSS is asserted against the C5
/// budget and the ledger against its cap.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-009)
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn memory_budget_c5_unreachable_peers_stay_bounded() {
    let _measurement = measure_lock().await;
    let cluster = TestDownloadCluster::start_with_config(1, c5_config())
        .await
        .expect("cluster");
    let consumer = &cluster.node(0).state;
    let space = "space-c5-unreachable-peers";

    // A hash no provider can serve, so every cycle walks the provider set.
    let missing = "d".repeat(64);
    for i in 0..C5_UNREACHABLE_PEERS {
        let provider = iroh::SecretKey::from_bytes(&[(i as u8).wrapping_add(1); 32])
            .public()
            .to_string();
        consumer
            .content_providers
            .register(space, &missing, &provider)
            .await;
        cluster
            .grant_trust_from_absent(&provider, space)
            .await
            .expect("grant trust");
    }

    let mut sampler = RssSampler::new();
    let mut first_cycle_growth = 0u64;
    let mut failures_after_first_cycle = 0u64;

    for cycle in 0..C5_FETCH_CYCLES {
        let _ = fetch_blob_multi_source(consumer, space, &missing).await;
        sampler.sample(&format!("cycle_{}", cycle + 1));
        if cycle == 0 {
            first_cycle_growth = sampler.growth();
        } else {
            // Every provider is parked by now, so a cycle must not dial anyone:
            // the download stats record an attempt only when one was made.
            let recorded: u64 = consumer
                .download_stats
                .all_stats()
                .await
                .iter()
                .map(|stats| stats.failures + stats.successes)
                .sum();
            failures_after_first_cycle = recorded;
        }
    }

    let tracked = consumer.retry_ledger.tracked();
    let parked = consumer.retry_ledger.parked();
    let later_growth = sampler.growth().saturating_sub(first_cycle_growth);
    eprintln!(
        "C5 unreachable peers: {} peers, {} cycles -> {} KiB total growth \
         (first cycle {} KiB, later cycles {} KiB), {} tracked, {} parked, \
         {} provider attempts recorded in total",
        C5_UNREACHABLE_PEERS,
        C5_FETCH_CYCLES,
        sampler.growth(),
        first_cycle_growth,
        later_growth,
        tracked,
        parked,
        failures_after_first_cycle
    );

    assert_eq!(
        failures_after_first_cycle, C5_UNREACHABLE_PEERS as u64,
        "only the first cycle may dial: every peer is parked afterwards, so the \
         later cycles must add no provider attempt"
    );
    assert!(
        tracked <= kinhive_backend::sync::retry_ledger::MAX_TRACKED_PEERS,
        "the retry ledger must cap its tracked providers: {tracked} tracked, cap {}",
        kinhive_backend::sync::retry_ledger::MAX_TRACKED_PEERS
    );
    assert_eq!(
        parked,
        C5_UNREACHABLE_PEERS.min(kinhive_backend::sync::retry_ledger::MAX_TRACKED_PEERS),
        "every unreachable peer must be parked instead of redialled"
    );
    assert!(
        later_growth <= C5_FLAT_GROWTH_ALLOWANCE_KIB,
        "RSS must not grow with the cycle count once every peer is parked: \
         {} later cycles added {} KiB (allowance {} KiB) — the fetcher is redialling dead peers",
        C5_FETCH_CYCLES - 1,
        later_growth,
        C5_FLAT_GROWTH_ALLOWANCE_KIB
    );

    sampler.assert_peak_under(C5_UNREACHABLE_PEERS_BUDGET_KIB);
    cluster.close().await;
}

// ── C3 configuration (initiative #391) ───────────────────────────────────────
//
// C3 is a node joined to a space with M ≤ 100k files, metadata only. The whole
// remote manifest is resident as a `Vec<IncomingManifestEntry>` for the duration
// of one reconcile (`share_service::sync_read_mirror_once`), and the existing
// reconciler tests stop at 10k entries — the 100k test that exists covers the
// mirror-state cursor, not the manifest vector.

/// Peak RSS for a node joined to a space with M ≤ 100k files (KiB).
const C3_MANIFEST_BUDGET_KIB: u64 = 256 * 1024; // 256 MiB

/// Files in the C3 manifest. The configuration bounds M at 100k.
const C3_MANIFEST_ENTRIES: usize = 100_000;

/// Growth the C3 reconcile may add over the baseline (KiB).
///
/// Measured: 20,764 KiB for a 100k-entry manifest reconciled against matching
/// tracked state (~0.21 KiB/entry). The ceiling is ~4.7× the measurement so an
/// allocator or fixture shift does not fail the guard, while a manifest vector
/// that started retaining per-entry side tables would.
const C3_MANIFEST_GROWTH_KIB: u64 = 96 * 1024; // 96 MiB growth

/// Seed `entries` file entries into a fresh doc and return it.
///
/// The doc is written through `set_hash` with one shared blob, so the seed costs
/// one blob store write and no content transfer: C3 is the metadata-only
/// configuration, and the manifest is what the cycle reads. No `meta:file:`
/// rows are written because the matching tracked state means the cycle fetches
/// no content at all.
async fn seed_manifest_doc(
    state: &std::sync::Arc<kinhive_backend::AppState>,
    entries: usize,
) -> anyhow::Result<iroh_docs::api::Doc> {
    let doc = state.docs.create().await?;
    let author = state.docs.author_default().await?;
    let tag = state
        .blobs
        .add_bytes(Bytes::from_static(b"x"))
        .temp_tag()
        .await?;
    let hash = tag.hash();
    drop(tag);

    for i in 0..entries {
        doc.set_hash(author, format!("file:c3_{i:06}.txt"), hash, 1)
            .await?;
    }
    Ok(doc)
}

/// C3: a 100k-entry manifest must stay inside the configuration's budget.
///
/// The cycle reads the manifest through `doc.get_many` into a
/// `Vec<IncomingManifestEntry>` and hands the whole vector to the reconciler, so
/// the doc is opened by id — the vector under test is the same whether the
/// entries arrived over replication or were written locally, and replication is
/// a network property rather than a memory one. The mirror state is seeded to
/// match the manifest exactly, so the reconcile plans no actions: what is
/// measured is the resident manifest plus the merge that walks it, not the cost
/// of writing 100k files (a filesystem benchmark, not a memory one).
///
/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn memory_budget_c3_manifest_reconcile_100k_entries() {
    let _measurement = measure_lock().await;

    // The cycle bounds one manifest read by `share_manifest_timeout` (2 s by
    // default) and retries; a 100k-entry manifest over a local doc needs longer
    // than that, and a truncated read would measure a fraction of the vector.
    // The harness reads config from the environment at startup.
    // SAFETY: the test holds `MEASUREMENT_LOCK`, so no sibling memory test runs
    // concurrently in this binary.
    unsafe {
        std::env::set_var("SHARE_MANIFEST_TIMEOUT_SECS", "120");
        std::env::set_var("SHARE_MANIFEST_MAX_ATTEMPTS", "1");
    }

    with_app_state(|_app, state, dir| async move {
        // The data directory must outlive the cycle: the app's stores live in it.
        let _data_dir = dir;
        let doc = seed_manifest_doc(&state, C3_MANIFEST_ENTRIES).await?;
        let space = doc.id().to_string();

        // Tracked state that matches the manifest: the reconcile plans nothing,
        // so the measured cost is the manifest vector and the merge over it. The
        // manifest's content hash is the shared blob's, so every row carries it.
        let manifest_hash = doc
            .get_one(
                iroh_docs::store::Query::single_latest_per_key().key_exact("file:c3_000000.txt"),
            )
            .await?
            .expect("the seeded manifest must hold its first entry")
            .content_hash()
            .to_string();
        batch_insert_mirror_entries_with(
            &state.mirror_state.db_path(),
            &space,
            C3_MANIFEST_ENTRIES as u64,
            |i| format!("c3_{i:06}.txt"),
            |_| manifest_hash.clone(),
        );

        let mirror_root = tempfile::tempdir()?;

        let mut sampler = RssSampler::new();
        kinhive_backend::services::share_service::sync_read_mirror_once(
            &state,
            doc.id(),
            mirror_root.path().to_path_buf(),
        )
        .await?;
        sampler.sample("after_reconcile");

        let progress = state
            .read_sync
            .get_progress(&space)
            .await
            .expect("the cycle must report progress for the share");

        eprintln!(
            "C3 manifest reconcile: {} manifest entries reconciled against matching tracked \
             state -> {} planned, peak {} KiB (budget {} KiB), growth {} KiB (budget {} KiB)",
            C3_MANIFEST_ENTRIES,
            progress.total_items.unwrap_or(0),
            sampler.peak(),
            C3_MANIFEST_BUDGET_KIB,
            sampler.growth(),
            C3_MANIFEST_GROWTH_KIB
        );

        // A manifest that never reached the reconciler would pass the budget for
        // the wrong reason. The cycle reports the plan size, so a plan of zero
        // is the honest statement that every entry was matched — and the mirror
        // state holds exactly that many rows.
        assert_eq!(
            progress.total_items,
            Some(0),
            "matching tracked state must plan no actions"
        );
        assert!(
            state
                .mirror_state
                .get_entry(&space, "c3_099999.txt")
                .await
                .expect("read mirror entry")
                .is_some(),
            "the seeded tracked state must cover the last manifest entry"
        );

        sampler.assert_peak_under(C3_MANIFEST_BUDGET_KIB);
        sampler.assert_growth_under(C3_MANIFEST_GROWTH_KIB);
        Ok(())
    })
    .await
    .expect("C3 manifest reconcile");
}

// ── Component growth tests (initiative #391) ─────────────────────────────────
//
// The four structures below grow with an input the configurations do not bound:
// shares ever started, streams accumulated, stream length, and the size of the
// trust corpus. A configuration snapshot cannot see any of them, which is why
// each gets its own growth test.

/// Shares the sync-progress test starts and stops. The C2 configuration bounds
/// the number of spaces at 50.
const SYNC_PROGRESS_SHARES: u64 = 50;

/// Residual growth after every share's sync task is stopped (KiB).
///
/// Measured on a debug build over 50 shares started and stopped, with the
/// task-spawn path warmed before the baseline: 1,480–1,728 KiB once the
/// snapshots are released, against 2,208–2,656 KiB while both maps still held
/// 50 entries each. The difference is the per-share state; the rest is the
/// sync loop's own churn. The ceiling leaves ~2.4× headroom over the measured
/// peak.
const SYNC_PROGRESS_RESIDUAL_GROWTH_KIB: u64 = 4 * 1024; // 4 MiB growth

/// `ReadSyncManager` must keep the per-share state it holds bounded.
///
/// The maps that hold per-share progress and the event throttle are keyed by
/// share id and released when the share's sync stops, so a node that joins and
/// leaves spaces holds state for the shares it is syncing now rather than for
/// every share it ever synced.
///
/// Spec: specs/sync-reconciliation.md § "Sync Progress Reporting" [SYNC-012]
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn memory_budget_read_sync_progress_released_on_stop() {
    let _measurement = measure_lock().await;

    let manager = kinhive_backend::sync::ReadSyncManager::new();

    // A namespace id is an ed25519 public key, so the ids are derived from
    // distinct secrets rather than formatted from a counter.
    let doc_ids: Vec<iroh_docs::NamespaceId> = (1..=SYNC_PROGRESS_SHARES as u8)
        .map(|seed| {
            iroh_docs::NamespaceSecret::from_bytes(&[seed; 32])
                .public_key()
                .into()
        })
        .collect();

    // The first spawned task grows the allocator's arenas by megabytes, which
    // would otherwise land in the residual and hide the per-share state this
    // test bounds. Warm that path before the baseline is taken.
    let warmup = iroh_docs::NamespaceSecret::from_bytes(&[0; 32])
        .public_key()
        .into();
    manager
        .start_or_replace(warmup, std::future::pending::<()>())
        .await;
    assert!(manager.stop_doc(&warmup).await);
    let mut sampler = RssSampler::new();

    // Every share gets a distinct namespace id, a progress snapshot and an
    // event-throttle entry, then its task is stopped.
    for (i, doc_id) in doc_ids.iter().enumerate() {
        let share_id = doc_id.to_string();
        let index = i as u64;

        manager
            .start_or_replace(*doc_id, std::future::pending::<()>())
            .await;
        // The scenario must populate both maps, or the bound below is vacuous.
        let before = manager.tracked_share_state().await;
        manager
            .set_progress(
                &share_id,
                kinhive_backend::api_types::SyncPhase::ApplyingPlan,
                index,
                Some(SYNC_PROGRESS_SHARES),
                format!("share {index}"),
            )
            .await;
        // A throttle entry is created lazily by the emission gate, which is the
        // only writer of `event_progress`.
        manager
            .should_emit_progress_event(&share_id, index + 1, Some(SYNC_PROGRESS_SHARES))
            .await;
        let populated = manager.tracked_share_state().await;
        assert_eq!(
            (populated.0, populated.1),
            (before.0 + 1, before.1 + 1),
            "share {index} must add one progress and one event-throttle entry"
        );
        assert!(
            manager.stop_doc(doc_id).await,
            "the sync task for share {index} must have been running"
        );
        assert_eq!(
            manager.tracked_share_state().await,
            (0, 0),
            "stopping share {index} must release its per-share state"
        );
    }
    sampler.sample("after_stop");

    let mut still_running = 0u64;
    for doc_id in &doc_ids {
        if manager.is_running(doc_id).await {
            still_running += 1;
        }
    }
    let (progress_entries, throttle_entries) = manager.tracked_share_state().await;

    eprintln!(
        "sync progress: {} shares started and stopped -> {} still running, \
         progress map {} entries, event throttle map {} entries, \
         growth {} KiB (budget {} KiB)",
        SYNC_PROGRESS_SHARES,
        still_running,
        progress_entries,
        throttle_entries,
        sampler.growth(),
        SYNC_PROGRESS_RESIDUAL_GROWTH_KIB
    );

    assert_eq!(
        still_running, 0,
        "every stopped share must release its task"
    );
    assert_eq!(
        progress_entries, 0,
        "a stopped share must hold no progress entry"
    );
    assert_eq!(
        throttle_entries, 0,
        "a stopped share must hold no event-throttle entry"
    );

    sampler.assert_growth_under(SYNC_PROGRESS_RESIDUAL_GROWTH_KIB);
}

/// Streams the projection-rebuild test seeds, per stream kind.
const PROJECTION_REBUILD_STREAMS: u64 = 2_000;

/// Events per seeded stream in the projection-rebuild test.
const PROJECTION_REBUILD_EVENTS_PER_STREAM: u64 = 4;

/// Growth the boot-time projection rebuild may add (KiB).
///
/// Measured: 6,088 KiB for 2,000 ticket + 2,000 peer + 2,000 trust streams of
/// four events each (~1 KiB/stream). The stream-id list is the structure that
/// grows with accumulated history, so the ceiling is set an order of magnitude
/// above the measurement rather than at it.
const PROJECTION_REBUILD_GROWTH_KIB: u64 = 64 * 1024; // 64 MiB growth

/// The boot-time projection rebuild must stay bounded in the number of streams.
///
/// `rebuild_projection_caches` runs on every boot and materialises every
/// matching stream id before replaying the streams one at a time. The stream-id
/// list is the structure that grows with the node's accumulated history, so the
/// test seeds many short streams rather than a few long ones.
///
/// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn memory_budget_projection_cache_rebuild_many_streams() {
    let _measurement = measure_lock().await;

    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("tickets.sqlite3");
    // Open once so the schema exists, then seed through the transaction helper.
    kinhive_backend::ticket_store::SqliteTicketStore::load(db_path.clone())
        .await
        .expect("init schema");

    for i in 0..PROJECTION_REBUILD_STREAMS {
        let ticket_id = format!("ticket-{i:05}");
        batch_append_events(
            &db_path,
            &format!("ticket:{ticket_id}"),
            PROJECTION_REBUILD_EVENTS_PER_STREAM,
            "TicketIssued",
            |_| {
                serde_json::json!({
                    "Issued": {
                        "ticket_id": ticket_id,
                        "share_id": format!("space-{i:05}"),
                        "mode": "Read",
                        "ticket": format!("ticket-string-{ticket_id}"),
                        "created_at": "2026-01-01T00:00:00Z",
                        "expires_at": null,
                        "link_expires_at": null,
                        "constraints": [],
                        "cedar_policy": null,
                        "entitlement_count": 1,
                        "max_uses_per_entitlement": 1
                    }
                })
                .to_string()
            },
        );

        let peer_id = format!("peer-{i:05}");
        batch_append_events(
            &db_path,
            &format!("peer:{peer_id}"),
            PROJECTION_REBUILD_EVENTS_PER_STREAM,
            "GrantCreated",
            |_| {
                serde_json::json!({
                    "GrantCreated": {
                        "node_id": peer_id,
                        "share_id": format!("space-{i:05}"),
                        "capability": "Read",
                        "entitlement_id": null
                    }
                })
                .to_string()
            },
        );

        let granter = trust_granter_id(i);
        batch_append_events(
            &db_path,
            &format!("trust:{granter}:peer-{i:05}"),
            PROJECTION_REBUILD_EVENTS_PER_STREAM,
            "SpaceTrustGranted",
            |_| {
                serde_json::json!({
                    "SpaceTrustGranted": {
                        "granter_node_id": granter,
                        "grantee_node_id": format!("peer-{i:05}"),
                        "space_id": format!("space-{i:05}"),
                        "capabilities": { "can_discover": true, "can_sync_from": true }
                    }
                })
                .to_string()
            },
        );
    }

    let store = kinhive_backend::ticket_store::SqliteTicketStore::load(db_path)
        .await
        .expect("load seeded store");

    let mut sampler = RssSampler::new();
    let stats = store
        .rebuild_projection_caches()
        .await
        .expect("rebuild projection caches");
    sampler.sample("after_rebuild");

    eprintln!(
        "projection rebuild: {} ticket + {} peer + {} trust streams \
         ({} events each) -> growth {} KiB (budget {} KiB)",
        stats.ticket_streams,
        stats.peer_streams,
        stats.trust_streams,
        PROJECTION_REBUILD_EVENTS_PER_STREAM,
        sampler.growth(),
        PROJECTION_REBUILD_GROWTH_KIB
    );

    assert_eq!(
        stats.ticket_streams, PROJECTION_REBUILD_STREAMS as usize,
        "every seeded ticket stream must be rebuilt"
    );
    assert_eq!(
        stats.peer_streams, PROJECTION_REBUILD_STREAMS as usize,
        "every seeded peer stream must be rebuilt"
    );
    assert_eq!(
        stats.trust_streams, PROJECTION_REBUILD_STREAMS as usize,
        "every seeded trust stream must be rebuilt"
    );

    sampler.assert_growth_under(PROJECTION_REBUILD_GROWTH_KIB);
}

/// Events in the long non-terminal stream. `STORE_SNAPSHOT_THRESHOLD` defaults
/// to 100, so this is well beyond it and no snapshot exists to shortcut the
/// replay.
const EVENT_REPLAY_STREAM_EVENTS: u64 = 20_000;

/// Events in the `edge:*` log the replay test folds.
const EVENT_REPLAY_EDGE_EVENTS: u64 = 5_000;

/// Growth one whole-stream replay may add (KiB).
///
/// Measured: 11,032 KiB for a 20k-event ticket stream, a 20k-event peer stream
/// and a 5k-stream `edge:*` fold (~0.28 KiB per event). The whole stream is
/// resident on each replay, so the ceiling sits well above the measurement but
/// far below what a stream an order of magnitude longer would need.
const EVENT_REPLAY_GROWTH_KIB: u64 = 64 * 1024; // 64 MiB growth

/// Query-time replay must stay bounded on a long non-terminal stream.
///
/// `materialize_ticket_projection` and `materialize_peer_grants_for_stream` load
/// the whole stream (`load_stream(.., None)`), and `edge_state()` folds the whole
/// `edge:*` log on demand. Compaction bounds age, not size, so a stream that
/// appends faster than the retention window accumulates is bounded only by its
/// event rate. This measures one replay of each.
///
/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn memory_budget_event_replay_long_non_terminal_stream() {
    let _measurement = measure_lock().await;

    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("tickets.sqlite3");
    kinhive_backend::ticket_store::SqliteTicketStore::load(db_path.clone())
        .await
        .expect("init schema");

    // A non-terminal ticket stream: one `Issued` then constraint updates, which
    // keep the ticket in `Pending` so compaction never folds it.
    let ticket_id = "ticket-long";
    batch_append_events(
        &db_path,
        &format!("ticket:{ticket_id}"),
        1,
        "TicketIssued",
        |_| {
            serde_json::json!({
                "Issued": {
                    "ticket_id": ticket_id,
                    "share_id": "space-long",
                    "mode": "Read",
                    "ticket": "ticket-string-long",
                    "created_at": "2026-01-01T00:00:00Z",
                    "expires_at": null,
                    "link_expires_at": null,
                    "constraints": [],
                    "cedar_policy": null,
                    "entitlement_count": 1,
                    "max_uses_per_entitlement": 1
                }
            })
            .to_string()
        },
    );
    // `append_events` numbers from 1, so the follow-up events start at 2.
    let mut connection = rusqlite::Connection::open(&db_path).expect("open for continuation");
    {
        let transaction = connection.transaction().expect("continuation transaction");
        let mut statement = transaction
            .prepare(
                "INSERT INTO events (stream_id, event_type, payload, metadata, sequence) \
                 VALUES (?1, ?2, ?3, NULL, ?4)",
            )
            .expect("prepare continuation insert");
        for i in 1..EVENT_REPLAY_STREAM_EVENTS {
            statement
                .execute(rusqlite::params![
                    format!("ticket:{ticket_id}"),
                    "ConstraintsUpdated",
                    serde_json::json!({ "ConstraintsUpdated": { "new_max_uses": 1 + i } })
                        .to_string(),
                    i as i64 + 1
                ])
                .expect("insert continuation event");
        }
        drop(statement);
        transaction.commit().expect("commit continuation");
    }
    drop(connection);

    // A non-terminal peer stream: one grant, then nothing that revokes it.
    let peer_id = "peer-long";
    batch_append_events(
        &db_path,
        &format!("peer:{peer_id}"),
        1,
        "GrantCreated",
        |_| {
            serde_json::json!({
                "GrantCreated": {
                    "node_id": peer_id,
                    "share_id": "space-long",
                    "capability": "Read",
                    "entitlement_id": null
                }
            })
            .to_string()
        },
    );
    let mut connection = rusqlite::Connection::open(&db_path).expect("open for peer continuation");
    {
        let transaction = connection
            .transaction()
            .expect("peer continuation transaction");
        let mut statement = transaction
            .prepare(
                "INSERT INTO events (stream_id, event_type, payload, metadata, sequence) \
                 VALUES (?1, ?2, ?3, NULL, ?4)",
            )
            .expect("prepare peer continuation insert");
        for i in 1..EVENT_REPLAY_STREAM_EVENTS {
            statement
                .execute(rusqlite::params![
                    format!("peer:{peer_id}"),
                    "Whitelisted",
                    serde_json::json!({ "Whitelisted": { "node_id": peer_id } }).to_string(),
                    i as i64 + 1
                ])
                .expect("insert peer continuation event");
        }
        drop(statement);
        transaction.commit().expect("commit peer continuation");
    }
    drop(connection);

    // The `edge:*` log `edge_state()` folds on demand.
    for i in 0..EVENT_REPLAY_EDGE_EVENTS {
        let edge_id = format!("edge-{i:05}");
        batch_append_events(
            &db_path,
            &format!("edge:{edge_id}"),
            1,
            "EdgeOffered",
            |_| {
                serde_json::json!({
                    "EdgeOffered": {
                        "edge_id": edge_id,
                        "space_id": format!("space-{i:05}"),
                        "capability": "Read",
                        "provenance_author": "author-long",
                        "entitlement_id": null
                    }
                })
                .to_string()
            },
        );
    }

    let store = kinhive_backend::ticket_store::SqliteTicketStore::load(db_path)
        .await
        .expect("load seeded store");

    let mut sampler = RssSampler::new();

    let ticket = store
        .get_projected_issued_ticket(ticket_id)
        .await
        .expect("materialize ticket projection")
        .expect("the ticket stream must project");
    sampler.sample("after_ticket_replay");

    let grants = store
        .projected_peer_grants_for_node(peer_id)
        .await
        .expect("materialize peer grants");
    sampler.sample("after_peer_replay");

    let edges = store.edge_state().await.expect("fold edge state");
    sampler.sample("after_edge_fold");

    eprintln!(
        "event replay: {} events on a non-terminal ticket stream, {} on a peer stream, \
         {} edge streams -> growth {} KiB (budget {} KiB)",
        EVENT_REPLAY_STREAM_EVENTS,
        EVENT_REPLAY_STREAM_EVENTS,
        EVENT_REPLAY_EDGE_EVENTS,
        sampler.growth(),
        EVENT_REPLAY_GROWTH_KIB
    );

    assert_eq!(
        ticket.id, ticket_id,
        "the ticket projection must be the seeded one"
    );
    assert_eq!(
        grants.len(),
        1,
        "the peer stream must project its single live grant"
    );
    assert!(
        !edges.edges.is_empty(),
        "the edge fold must see the seeded edges"
    );

    sampler.assert_growth_under(EVENT_REPLAY_GROWTH_KIB);
}

/// Spaces the trust-discoverable test seeds. The C2 configuration bounds the
/// number of spaces at 50.
const TRUST_DISCOVERABLE_SPACES: u64 = 50;

/// Grants per seeded trust row.
const TRUST_DISCOVERABLE_GRANTS_PER_ROW: u64 = 200;

/// Growth one `list_discoverable` call may add (KiB).
///
/// Measured: 1,608 KiB for 50 rows × 200 grants (10,000 decoded grants,
/// ~0.16 KiB per grant). The whole corpus is decoded on every request, so the
/// ceiling is set an order of magnitude above the measurement.
const TRUST_DISCOVERABLE_GROWTH_KIB: u64 = 32 * 1024; // 32 MiB growth

/// `GET /api/trust/discoverable` must stay bounded in the size of the corpus.
///
/// `list_discoverable` selects every row of `trust_state_cache` and decodes each
/// into a full `TrustState`, so the whole corpus is resident on every request.
/// The rows are seeded for one grantee — the node that queries — so each is a
/// candidate the endpoint must decode.
///
/// Spec: specs/authorization.md § "Trust API Contract"
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn memory_budget_trust_discoverable_many_grants() {
    let _measurement = measure_lock().await;

    with_app_state(|_app, state, dir| async move {
        let db_path = dir.path().join("tickets.sqlite3");
        let our_node_id = state.our_node_id.clone();
        batch_insert_trust_state_cache(
            &db_path,
            &our_node_id,
            TRUST_DISCOVERABLE_SPACES,
            TRUST_DISCOVERABLE_GRANTS_PER_ROW,
        );

        let mut sampler = RssSampler::new();
        let entries = kinhive_backend::services::trust_service::list_discoverable(&state)
            .await
            .expect("list discoverable");
        sampler.sample("after_list_discoverable");

        eprintln!(
            "trust discoverable: {} rows x {} grants -> {} entries, growth {} KiB \
             (budget {} KiB)",
            TRUST_DISCOVERABLE_SPACES,
            TRUST_DISCOVERABLE_GRANTS_PER_ROW,
            entries.len(),
            sampler.growth(),
            TRUST_DISCOVERABLE_GROWTH_KIB
        );

        assert_eq!(
            entries.len() as u64,
            TRUST_DISCOVERABLE_SPACES * TRUST_DISCOVERABLE_GRANTS_PER_ROW,
            "every seeded grant must be discoverable"
        );

        sampler.assert_growth_under(TRUST_DISCOVERABLE_GROWTH_KIB);
        Ok(())
    })
    .await
    .expect("trust discoverable");
}
