//! Stream a stored blob into a destination writer.
//!
//! The apply phase writes a fetched blob straight from the local store into its
//! destination: the blob's bytes are read out of the store and written to the
//! destination's temporary file, so no copy of the file is materialized between
//! the two.
//!
//! The store's export API is asynchronous while the apply phase is synchronous,
//! so a producer task reads the export stream and hands the writer coalesced
//! blocks over a bounded channel: the writer's pace drives the read, and one
//! block is resident per in-flight blob regardless of the blob's size.
//!
//! Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-010)

use std::io;

use bytes::{Bytes, BytesMut};
use futures_util::StreamExt;
use iroh_blobs::Hash;
use iroh_blobs::api::Store;
use iroh_blobs::api::proto::ExportRangesItem;
use tokio::sync::mpsc;

use crate::sync::safe_root::{ChunkSource, STREAM_CHUNK};

/// Blocks the producer may read ahead of the writer.
const BLOCK_QUEUE: usize = 4;

/// A blob in the local store, read on demand.
///
/// The export stream is opened on the first chunk, so a batch of sources costs
/// nothing until the apply phase reaches it. The runtime handle is captured at
/// construction, while the caller is still in async context: the read itself
/// happens on a blocking thread, which has no runtime of its own.
#[derive(Debug)]
pub struct BlobSource {
    store: Store,
    hash: Hash,
    size: u64,
    handle: tokio::runtime::Handle,
    open: Option<mpsc::Receiver<io::Result<Bytes>>>,
}

impl BlobSource {
    /// Read `hash`, whose complete size in the store is `size`.
    ///
    /// Fails when called outside a runtime: there is no runtime to read the
    /// store on.
    pub fn new(store: Store, hash: Hash, size: u64) -> io::Result<Self> {
        Ok(Self {
            store,
            hash,
            size,
            handle: tokio::runtime::Handle::try_current()
                .map_err(|_| io::Error::other("a blob source requires a tokio runtime"))?,
            open: None,
        })
    }

    pub fn hash(&self) -> Hash {
        self.hash
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    fn open(&mut self) -> io::Result<()> {
        self.open = None;
        self.open = Some(spawn_reader(
            self.handle.clone(),
            self.store.clone(),
            self.hash,
        ));
        Ok(())
    }
}

impl ChunkSource for BlobSource {
    fn expected_len(&self) -> u64 {
        self.size
    }

    fn next_chunk(&mut self) -> Option<io::Result<Bytes>> {
        if self.open.is_none()
            && let Err(err) = self.open()
        {
            return Some(Err(err));
        }
        self.open.as_mut()?.blocking_recv()
    }

    fn rewind(&mut self) -> io::Result<()> {
        self.open()
    }
}

/// Read `hash` from `store` on the runtime and feed the returned channel.
///
/// The export yields one leaf per block; leaves are coalesced up to
/// [`STREAM_CHUNK`] so a large blob reaches the destination in a bounded number
/// of writes.
fn spawn_reader(
    handle: tokio::runtime::Handle,
    store: Store,
    hash: Hash,
) -> mpsc::Receiver<io::Result<Bytes>> {
    let (tx, rx) = mpsc::channel(BLOCK_QUEUE);
    handle.spawn(async move {
        let mut stream = store.export_ranges(hash, ..).stream();
        let mut pending = BytesMut::with_capacity(STREAM_CHUNK);
        while let Some(item) = stream.next().await {
            match item {
                ExportRangesItem::Size(_) => {}
                ExportRangesItem::Data(leaf) => {
                    pending.extend_from_slice(&leaf.data);
                    if pending.len() >= STREAM_CHUNK
                        && tx.send(Ok(pending.split().freeze())).await.is_err()
                    {
                        return;
                    }
                }
                ExportRangesItem::Error(err) => {
                    let _ = tx.send(Err(io::Error::other(err.to_string()))).await;
                    return;
                }
            }
        }
        if !pending.is_empty() {
            let _ = tx.send(Ok(pending.freeze())).await;
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh_blobs::store::mem::MemStore;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime")
    }

    fn read_whole(source: &mut dyn ChunkSource) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(chunk) = source.next_chunk() {
            out.extend_from_slice(&chunk.expect("chunk"));
        }
        out
    }

    /// A source read from a blocking thread yields the stored bytes in order,
    /// in blocks no larger than `STREAM_CHUNK`.
    ///
    /// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-010)
    #[test]
    fn a_blob_source_streams_the_stored_bytes_from_a_blocking_thread() {
        let payload: Vec<u8> = (0..700 * 1024).map(|i| (i % 251) as u8).collect();
        let rt = runtime();
        let (store, hash) = rt.block_on(async {
            let store: Store = MemStore::new().into();
            let hash = store
                .add_bytes(Bytes::from(payload.clone()))
                .temp_tag()
                .await
                .expect("add")
                .hash();
            (store, hash)
        });

        let mut source = rt
            .block_on(async { BlobSource::new(store, hash, payload.len() as u64) })
            .expect("blob source");
        let mut read = Vec::new();
        let mut largest = 0;
        while let Some(chunk) = source.next_chunk() {
            let chunk = chunk.expect("chunk");
            largest = largest.max(chunk.len());
            read.extend_from_slice(&chunk);
        }
        assert_eq!(read, payload, "the source yields the stored bytes in order");
        assert!(
            largest <= STREAM_CHUNK,
            "a chunk must not exceed one stream block: {largest}"
        );
        assert_eq!(source.expected_len(), payload.len() as u64);
    }

    /// A source that is rewound streams the same bytes again, so a write that
    /// needs a second pass (a case-fold collision retried under an alias) does
    /// not have to buffer the file.
    ///
    /// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-010)
    #[test]
    fn a_rewound_source_streams_the_same_bytes_again() {
        let payload: Vec<u8> = (0..40 * 1024).map(|i| (i % 253) as u8).collect();
        let rt = runtime();
        let (store, hash) = rt.block_on(async {
            let store: Store = MemStore::new().into();
            let hash = store
                .add_bytes(Bytes::from(payload.clone()))
                .temp_tag()
                .await
                .expect("add")
                .hash();
            (store, hash)
        });

        let mut source = rt
            .block_on(async { BlobSource::new(store, hash, payload.len() as u64) })
            .expect("blob source");
        assert_eq!(read_whole(&mut source), payload);
        source.rewind().expect("rewind");
        assert_eq!(read_whole(&mut source), payload);
    }

    /// A hash the store does not hold reports an error instead of a short read.
    ///
    /// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-010)
    #[test]
    fn a_missing_blob_reports_an_error() {
        let rt = runtime();
        let store: Store = rt.block_on(async { MemStore::new().into() });
        let missing = Hash::new(b"never stored anywhere");
        let mut source = rt
            .block_on(async { BlobSource::new(store, missing, 21) })
            .expect("blob source");
        let first = source.next_chunk().expect("a chunk or an error");
        assert!(first.is_err(), "a missing blob must not read as empty");
    }
}
