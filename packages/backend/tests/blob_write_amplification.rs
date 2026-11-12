//! A read-mirror cycle writes each byte of a blob twice, not three times.
//!
//! The fetch writes the blob into the local store and the apply phase writes it
//! out to the mirror; nothing in between materializes a copy of the file on
//! disk. The measurement is the process's own write counter, so the assertion
//! is about bytes written rather than about wall-clock or a mount's free space.
//!
//! Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-010)

mod common;

use std::io;

use anyhow::Result;
use bytes::Bytes;
use common::test_download_cluster::TestDownloadCluster;
use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::sync::multi_source_download::fetch_blob_multi_source;
use kinhive_backend::sync::{LocalRelPath, SafeRelativePath, SafeRoot, WriteMode};

/// Size of the blob the cycle moves.
///
/// Large enough that the cycle's fixed writes (SQLite rows, the store's
/// outboard) are noise beside the payload, small enough to keep the suite fast.
const BLOB_BYTES: usize = 8 * 1024 * 1024;

/// Writes one cycle may make, as a multiple of the blob's size in percent.
///
/// The two structural copies are the store's data file and the mirror file. A
/// third copy — the removed store→staging export — would put the cycle at ~300%.
const WRITE_BUDGET_PERCENT: u64 = 250;

/// Bytes this process has written, from `/proc/self/io`.
///
/// `wchar` counts bytes handed to write syscalls, so it captures both the
/// fetch's write into the store and the apply's write into the mirror. It is
/// read from the test process because the whole cycle runs in it.
fn bytes_written() -> io::Result<u64> {
    let io = std::fs::read_to_string("/proc/self/io")?;
    for line in io.lines() {
        if let Some(value) = line.strip_prefix("wchar:") {
            return value
                .trim()
                .parse()
                .map_err(|e| io::Error::other(format!("unparsable wchar: {e}")));
        }
    }
    Err(io::Error::other("/proc/self/io has no wchar line"))
}

/// Fetch a blob of `BLOB_BYTES` from a provider and apply it to a mirror root,
/// returning the bytes the whole cycle wrote.
async fn cycle_writes() -> Result<u64> {
    let cluster = TestDownloadCluster::start(2).await?;
    let space = "space-write-amplification";
    let consumer = &cluster.node(0).state;

    let payload: Vec<u8> = (0..BLOB_BYTES)
        .map(|i| (i.wrapping_mul(37) >> 9) as u8)
        .collect();
    let payload = Bytes::from(payload);
    let hash = cluster
        .ingest_blob_for(1, 0, space, payload.clone())
        .await?;
    cluster
        .grant_trust(
            1,
            0,
            space,
            TrustCaps {
                can_discover: true,
                can_sync_from: true,
            },
        )
        .await?;

    let mirror_root = tempfile::tempdir()?;
    let local = LocalRelPath::from_wire(
        &SafeRelativePath::parse(b"payload.bin").map_err(|e| anyhow::anyhow!("{e}"))?,
    );

    let before = bytes_written()?;
    let (blob, was_remote) = fetch_blob_multi_source(consumer, space, &hash.to_string()).await?;
    assert!(was_remote, "the blob must cross the network to be fetched");
    assert_eq!(
        blob.size(),
        BLOB_BYTES as u64,
        "the source is the whole blob"
    );
    // The write streams out of the store and reading a chunk blocks, so it runs
    // on the blocking pool here exactly as the apply phase runs it in production.
    let mirror = mirror_root.path().to_path_buf();
    tokio::task::spawn_blocking(move || {
        let root = SafeRoot::new(&mirror).expect("safe root");
        let mut blob = blob;
        root.write_atomic_from_chunks(&local, &mut blob, WriteMode::CreateNew)
    })
    .await?
    .expect("apply blob");
    let after = bytes_written()?;

    assert_eq!(
        std::fs::metadata(mirror_root.path().join("payload.bin"))?.len(),
        BLOB_BYTES as u64,
        "the applied file must be complete"
    );
    assert_eq!(
        std::fs::read(mirror_root.path().join("payload.bin"))?,
        payload,
        "the applied file must hold the fetched bytes"
    );

    cluster.close().await;
    Ok(after.saturating_sub(before))
}

/// One cycle over a blob of size S writes at most 2.5·S bytes.
///
/// The two copies are the store's data file and the mirror file. The allowance
/// above 2·S covers the store's outboard (a hash tree beside the data file) and
/// the cycle's own bookkeeping. A third full copy of the payload — the store's
/// export into a staging directory, which the apply phase then read back —
/// would push the cycle past the budget.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-010)
#[tokio::test(flavor = "multi_thread")]
async fn a_cycle_writes_each_byte_twice() -> Result<()> {
    let written = cycle_writes().await?;
    let budget = BLOB_BYTES as u64 * WRITE_BUDGET_PERCENT / 100;
    eprintln!(
        "write amplification: {} MiB blob -> {} MiB written ({}% of the blob, budget {} MiB)",
        BLOB_BYTES / (1024 * 1024),
        written / (1024 * 1024),
        written * 100 / BLOB_BYTES as u64,
        budget / (1024 * 1024)
    );
    assert!(
        written <= budget,
        "a cycle over a {} MiB blob wrote {} MiB ({}% of the blob, budget {}%): the \
         apply phase is materializing a copy of the file between the store and the mirror",
        BLOB_BYTES / (1024 * 1024),
        written / (1024 * 1024),
        written * 100 / BLOB_BYTES as u64,
        WRITE_BUDGET_PERCENT
    );
    Ok(())
}
