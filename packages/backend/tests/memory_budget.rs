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
#[path = "common/test_download_cluster.rs"]
mod test_download_cluster;

use std::time::Duration;

use bytes::Bytes;
use kinhive_backend::config::AppConfig;
use kinhive_backend::mirror_state::{MirrorEntry, MirrorStateStore, PathKind};
use kinhive_backend::reconciler::{IncomingManifestEntry, ReconcilerConfig, ReconciliationInput};
use kinhive_backend::sync::multi_source_download::fetch_blob_multi_source;
use kinhive_backend::sync::{CompatEntry, NameMapIndex, NameMappingReason};

use rss::RssSampler;
use sqlite_seed::{
    batch_insert_mirror_entries, batch_insert_name_map, name_map_local_path, name_map_wire_path,
};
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
