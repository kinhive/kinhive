//! Disk staging for fetched blobs.
//!
//! A blob fetched from a provider is written into the local blob store, then
//! exported to a staging file on disk and handed to the apply phase as a path.
//! Holding a path instead of the blob's bytes keeps resident memory flat in
//! blob size: the store pages the transfer to disk, the export streams it with
//! a fixed buffer, and the apply phase streams it again into the destination's
//! temporary file.
//!
//! Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-010)

use std::path::{Path, PathBuf};

use iroh_blobs::Hash;
use iroh_blobs::api::Store;

/// A blob materialized on disk, removed when the handle is dropped.
#[derive(Debug)]
pub struct StagedBlob {
    path: PathBuf,
    size: u64,
}

impl StagedBlob {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn size(&self) -> u64 {
        self.size
    }
}

impl Drop for StagedBlob {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The directory fetched blobs are staged in.
#[derive(Debug, Clone)]
pub struct BlobStaging {
    dir: PathBuf,
}

impl BlobStaging {
    /// Stage into `dir`, creating it if needed.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Export `hash` from `blobs` into a fresh staging file.
    ///
    /// The blob must already be complete in the store; a partial entry is an
    /// error rather than a short file, so a caller never applies a truncated
    /// blob.
    pub async fn stage_from_store(&self, blobs: &Store, hash: Hash) -> std::io::Result<StagedBlob> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let path = self
            .dir
            .join(format!("{}-{}.blob", hash.to_hex(), next_stage_seq()));
        let size = blobs
            .export(hash, &path)
            .await
            .map_err(std::io::Error::other)?;
        Ok(StagedBlob { path, size })
    }

    /// Remove every staging file left behind by a previous run.
    ///
    /// A crashed cycle leaves its staged blobs on disk; nothing else references
    /// them, so startup clears the directory instead of letting it grow.
    pub fn clear(&self) -> std::io::Result<()> {
        match std::fs::remove_dir_all(&self.dir) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }
}

fn next_stage_seq() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    SEQ.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;

    #[tokio::test]
    async fn a_staged_blob_is_removed_when_dropped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store_dir = dir.path().join("blobs");
        std::fs::create_dir_all(&store_dir).expect("store dir");
        let fs_store = iroh_blobs::store::fs::FsStore::load(&store_dir)
            .await
            .expect("store");
        let store: Store = fs_store.into();
        let tag = store
            .add_bytes(Bytes::from_static(b"staged payload"))
            .temp_tag()
            .await
            .expect("add");

        let staging = BlobStaging::new(dir.path().join("staging"));
        let staged = staging
            .stage_from_store(&store, tag.hash())
            .await
            .expect("stage");
        let path = staged.path().to_path_buf();
        assert_eq!(staged.size(), 14);
        assert_eq!(
            std::fs::read(&path).expect("read staged"),
            b"staged payload"
        );

        drop(staged);
        assert!(!path.exists(), "the staged file is removed with its handle");
    }

    #[test]
    fn clearing_an_absent_staging_dir_is_not_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let staging = BlobStaging::new(dir.path().join("never-created"));
        staging.clear().expect("clear");
    }
}
