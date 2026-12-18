//! Manifest pages, the snapshot Merkle root and the snapshot index.
//!
//! A snapshot is a set of encrypted pages, one per path bucket (and part where
//! a bucket outgrows one page). Every page has two layers: a plaintext storage
//! section naming the ciphertext hashes and sizes of its live entries, and a
//! meaning section encrypted with AES-256-GCM-SIV under the epoch key. SIV is
//! deterministic, so a page that did not change keeps its ciphertext and hash
//! within a key epoch, and a rotation changes every page hash.
//!
//! The snapshot index lists the page hashes and is the blob the head's `root`
//! addresses; its bytes hash to the root, so a holder fetches the index by the
//! root hash, verifies the Merkle root over the page hashes, and fetches only
//! the pages it does not hold.

use std::fmt;

use aes_gcm::Nonce as AesNonce;
use aes_gcm::aead::{Aead, Key, KeyInit, Payload};
use aes_gcm_siv::Aes256GcmSiv;
use serde::{Deserialize, Serialize};

use crate::bounded::{BoundError, BoundedBytes, BoundedVec};
use crate::key::SymKey;

/// Version byte of a manifest page.
pub const PAGE_VERSION: u8 = 1;

/// Version byte of the snapshot index.
pub const SNAPSHOT_INDEX_VERSION: u8 = 1;

/// The number of path buckets a snapshot's pages are split into.
///
/// Fixed by prototype 2 (manifest diff at 10 000 and 100 000 files): 256
/// buckets keep the average page under 80 KiB at 100 000 files while a change
/// touches one page out of the 256.
pub const PAGE_BUCKET_COUNT: u16 = 256;

/// Most entries one page may carry.
pub const MAX_PAGE_ENTRIES: usize = 256;

/// The plaintext budget of one page's meaning section.
pub const MAX_PAGE_MEANING_BYTES: usize = 1024 * 1024;

/// The ciphertext budget of one page's meaning section.
pub const MAX_PAGE_MEANING_CIPHERTEXT: usize = MAX_PAGE_MEANING_BYTES + 16;

/// Most ciphertext references one page's storage section may carry.
pub const MAX_PAGE_REFS: usize = 2048;

/// The largest encoding of one page.
pub const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;

/// Most ciphertext references one entry may carry.
pub const MAX_ENTRY_REFS: usize = 64;

/// The longest path one entry may name.
pub const MAX_ENTRY_PATH_BYTES: usize = 16 * 1024;

/// Most pages one snapshot index may list.
pub const MAX_PAGES: usize = 2048;

/// The largest encoding of a snapshot index.
pub const MAX_INDEX_BYTES: usize = 128 * 1024;

/// Domain tag of a page's meaning-section AAD and encryption.
pub const MEANING_DOMAIN_TAG: &[u8] = b"kinhive/manifest-page/v1";

/// Domain tag of a bucket derivation.
pub const BUCKET_DOMAIN_TAG: &[u8] = b"kinhive/page-bucket/v1";

/// Domain tag of a Merkle leaf.
pub const MERKLE_LEAF_TAG: &[u8] = b"kinhive/page-leaf/v1";

/// Domain tag of a Merkle interior node.
pub const MERKLE_NODE_TAG: &[u8] = b"kinhive/page-node/v1";

/// A failure to encrypt, decode or verify a page or snapshot index.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageError {
    /// A format version this implementation does not know.
    UnsupportedVersion(u8),
    /// Authentication failed or the page is malformed.
    DecryptFailed,
    /// The plaintext of one page exceeds [`MAX_PAGE_MEANING_BYTES`].
    PageTooLarge { bytes: usize },
    /// The encoded page exceeds [`MAX_PAGE_BYTES`].
    EncodedPageTooLarge { bytes: usize },
    /// The encoded index exceeds [`MAX_INDEX_BYTES`].
    IndexTooLarge { bytes: usize },
    /// The index's Merkle root does not match its page hashes.
    RootMismatch,
    /// The path is empty or longer than [`MAX_ENTRY_PATH_BYTES`].
    BadPath,
    /// A bounded field does not fit its bound.
    Bound(BoundError),
}

impl fmt::Display for PageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported page format version {version}")
            }
            Self::DecryptFailed => f.write_str("page authentication failed"),
            Self::PageTooLarge { bytes } => {
                write!(f, "page plaintext of {bytes} bytes exceeds the page budget")
            }
            Self::EncodedPageTooLarge { bytes } => {
                write!(f, "encoded page of {bytes} bytes exceeds the page bound")
            }
            Self::IndexTooLarge { bytes } => {
                write!(f, "snapshot index of {bytes} bytes exceeds the bound")
            }
            Self::RootMismatch => f.write_str("the snapshot index root does not match its pages"),
            Self::BadPath => f.write_str("the entry path is empty or above its bound"),
            Self::Bound(err) => write!(f, "bounded field: {err}"),
        }
    }
}

impl std::error::Error for PageError {}

impl From<BoundError> for PageError {
    fn from(err: BoundError) -> Self {
        Self::Bound(err)
    }
}

/// One blob a manifest entry references, with its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CiphertextRef {
    /// BLAKE3 hash of the ciphertext blob (its store address).
    pub hash: [u8; 32],
    /// Size of the ciphertext blob, in bytes.
    pub size: u64,
}

/// The state of one manifest entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryKind {
    /// A present file. An empty file carries size zero and no ciphertext
    /// reference: the v1 zero-byte sentinel has no v2 equivalent.
    File {
        /// Plaintext size in bytes.
        size: u64,
        /// Modification time, seconds since the Unix epoch, when known.
        mtime_secs: Option<u64>,
        /// The per-version content key.
        content_key: [u8; 32],
        /// The ciphertext blobs of this version, empty for an empty file.
        ciphertexts: BoundedVec<CiphertextRef, MAX_ENTRY_REFS>,
    },
    /// A removed path. It keeps the removed version's reference so undelete
    /// can restore the version and a written-empty entry stays distinct from a
    /// deletion.
    Tombstone {
        /// The removed version's plaintext size.
        last_size: u64,
        /// The removed version's content key.
        last_content_key: [u8; 32],
        /// The removed version's ciphertext blobs.
        last_ciphertexts: BoundedVec<CiphertextRef, MAX_ENTRY_REFS>,
        /// The head sequence number at which the removal was sequenced.
        removed_seq: u64,
    },
}

/// One entry of a page's meaning section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// The canonical relative path, inside the encrypted meaning section.
    pub path: BoundedBytes<MAX_ENTRY_PATH_BYTES>,
    /// The entry's state.
    pub kind: EntryKind,
    /// The `seq` of the head that last changed this entry: the v2 revision
    /// marker in place of a docs timestamp.
    pub version_seq: u64,
}

impl ManifestEntry {
    /// A present file entry.
    pub fn file(
        path: impl Into<Vec<u8>>,
        size: u64,
        mtime_secs: Option<u64>,
        content_key: [u8; 32],
        ciphertexts: Vec<CiphertextRef>,
        version_seq: u64,
    ) -> Result<Self, PageError> {
        let path = BoundedBytes::new(path.into())?;
        if path.is_empty() {
            return Err(PageError::BadPath);
        }
        Ok(Self {
            path,
            kind: EntryKind::File {
                size,
                mtime_secs,
                content_key,
                ciphertexts: BoundedVec::new(ciphertexts)?,
            },
            version_seq,
        })
    }

    /// An empty file entry: size zero and no blob.
    pub fn empty_file(
        path: impl Into<Vec<u8>>,
        mtime_secs: Option<u64>,
        content_key: [u8; 32],
        version_seq: u64,
    ) -> Result<Self, PageError> {
        Self::file(path, 0, mtime_secs, content_key, Vec::new(), version_seq)
    }

    /// A tombstone keeping `last`'s version reference.
    pub fn tombstone(
        path: impl Into<Vec<u8>>,
        last_size: u64,
        last_content_key: [u8; 32],
        last_ciphertexts: Vec<CiphertextRef>,
        removed_seq: u64,
        version_seq: u64,
    ) -> Result<Self, PageError> {
        let path = BoundedBytes::new(path.into())?;
        if path.is_empty() {
            return Err(PageError::BadPath);
        }
        Ok(Self {
            path,
            kind: EntryKind::Tombstone {
                last_size,
                last_content_key,
                last_ciphertexts: BoundedVec::new(last_ciphertexts)?,
                removed_seq,
            },
            version_seq,
        })
    }

    /// The path as a string slice.
    pub fn path_str(&self) -> Option<&str> {
        std::str::from_utf8(self.path.as_bytes()).ok()
    }

    /// Whether this entry is a tombstone.
    pub fn is_tombstone(&self) -> bool {
        matches!(self.kind, EntryKind::Tombstone { .. })
    }

    /// Whether this entry is a written-empty file (not a tombstone).
    pub fn is_written_empty(&self) -> bool {
        matches!(
            &self.kind,
            EntryKind::File {
                size: 0,
                ciphertexts,
                ..
            } if ciphertexts.is_empty()
        )
    }

    /// The ciphertext references a live (non-tombstone) entry points at.
    pub fn live_refs(&self) -> &[CiphertextRef] {
        match &self.kind {
            EntryKind::File { ciphertexts, .. } => ciphertexts.as_slice(),
            EntryKind::Tombstone { .. } => &[],
        }
    }

    /// The entry's content key, whichever state it is in.
    pub fn content_key(&self) -> &[u8; 32] {
        match &self.kind {
            EntryKind::File { content_key, .. } => content_key,
            EntryKind::Tombstone {
                last_content_key, ..
            } => last_content_key,
        }
    }
}

/// The plaintext storage section: every ciphertext blob the page's live entries
/// reference, sorted by hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageSection {
    /// The referenced ciphertext blobs and sizes.
    pub refs: BoundedVec<CiphertextRef, MAX_PAGE_REFS>,
}

impl StorageSection {
    /// The storage section of a set of entries: the live refs, deduplicated by
    /// hash and sorted.
    pub fn for_entries(entries: &[ManifestEntry]) -> Result<Self, PageError> {
        let mut refs: Vec<CiphertextRef> = entries
            .iter()
            .flat_map(|entry| entry.live_refs().iter().copied())
            .collect();
        refs.sort_by_key(|reference| reference.hash);
        refs.dedup_by(|a, b| a.hash == b.hash);
        Ok(Self {
            refs: BoundedVec::new(refs)?,
        })
    }

    /// The hashes this section names.
    pub fn hashes(&self) -> impl Iterator<Item = &[u8; 32]> {
        self.refs.as_slice().iter().map(|reference| &reference.hash)
    }
}

/// The decrypted meaning section of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PagePlaintext {
    /// The page's entries, sorted by path.
    pub entries: BoundedVec<ManifestEntry, MAX_PAGE_ENTRIES>,
}

/// One encrypted manifest page: the plaintext storage section and the
/// SIV-encrypted meaning section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// Always [`PAGE_VERSION`].
    pub version: u8,
    /// The path bucket this page belongs to.
    pub bucket: u16,
    /// The part of the bucket, zero unless the bucket outgrew one page.
    pub part: u16,
    /// The plaintext storage section.
    pub storage: StorageSection,
    /// The encrypted meaning section.
    pub meaning: BoundedBytes<MAX_PAGE_MEANING_CIPHERTEXT>,
}

/// The bucket a path belongs to: the first two bytes of its tagged hash,
/// reduced modulo the bucket count.
pub fn bucket_for_path(path: &[u8]) -> u16 {
    let mut hasher = blake3::Hasher::new();
    hasher.update(BUCKET_DOMAIN_TAG);
    hasher.update(path);
    let digest = hasher.finalize();
    let bytes = digest.as_bytes();
    (u16::from_le_bytes([bytes[0], bytes[1]])) % PAGE_BUCKET_COUNT
}

fn meaning_aad(version: u8, bucket: u16, part: u16) -> Vec<u8> {
    let mut aad = Vec::with_capacity(MEANING_DOMAIN_TAG.len() + 5);
    aad.extend_from_slice(MEANING_DOMAIN_TAG);
    aad.push(version);
    aad.extend_from_slice(&bucket.to_le_bytes());
    aad.extend_from_slice(&part.to_le_bytes());
    aad
}

/// The fixed nonce of the SIV-style page encryption.
///
/// AES-GCM-SIV is deterministic for a fixed nonce: the synthetic IV derives
/// from the plaintext and the associated data, so the same page text under the
/// same epoch key always produces the same ciphertext.
const SIV_NONCE: [u8; 12] = [0u8; 12];

/// Encrypts one page under the epoch key.
///
/// Deterministic: the same entries, bucket, part and key produce the same
/// ciphertext and the same page hash. The storage section is derived from
/// `entries`; it names every ciphertext hash a live entry references.
pub fn encrypt_page(
    epoch_key: &SymKey,
    bucket: u16,
    part: u16,
    entries: &[ManifestEntry],
) -> Result<Page, PageError> {
    let plaintext = PagePlaintext {
        entries: BoundedVec::new(entries.to_vec())?,
    };
    let plain_bytes = postcard::to_stdvec(&plaintext).map_err(|_| PageError::DecryptFailed)?;
    if plain_bytes.len() > MAX_PAGE_MEANING_BYTES {
        return Err(PageError::PageTooLarge {
            bytes: plain_bytes.len(),
        });
    }
    let storage = StorageSection::for_entries(entries)?;
    let aad = meaning_aad(PAGE_VERSION, bucket, part);
    let cipher =
        Aes256GcmSiv::new(&Key::<Aes256GcmSiv>::try_from(&epoch_key[..]).expect("32-byte key"));
    let meaning = cipher
        .encrypt(
            &AesNonce::try_from(&SIV_NONCE[..]).expect("12-byte nonce"),
            Payload {
                msg: &plain_bytes,
                aad: &aad,
            },
        )
        .map_err(|_| PageError::DecryptFailed)?;
    Ok(Page {
        version: PAGE_VERSION,
        bucket,
        part,
        storage,
        meaning: BoundedBytes::new(meaning)?,
    })
}

/// Decrypts a page's meaning section under the epoch key.
pub fn decrypt_page(epoch_key: &SymKey, page: &Page) -> Result<PagePlaintext, PageError> {
    if page.version != PAGE_VERSION {
        return Err(PageError::UnsupportedVersion(page.version));
    }
    let aad = meaning_aad(page.version, page.bucket, page.part);
    let cipher =
        Aes256GcmSiv::new(&Key::<Aes256GcmSiv>::try_from(&epoch_key[..]).expect("32-byte key"));
    let clear = cipher
        .decrypt(
            &AesNonce::try_from(&SIV_NONCE[..]).expect("12-byte nonce"),
            Payload {
                msg: page.meaning.as_bytes(),
                aad: &aad,
            },
        )
        .map_err(|_| PageError::DecryptFailed)?;
    postcard::from_bytes(&clear).map_err(|_| PageError::DecryptFailed)
}

/// Encodes a page to its blob bytes.
pub fn encode_page(page: &Page) -> Result<Vec<u8>, PageError> {
    let bytes = postcard::to_stdvec(page).map_err(|_| PageError::DecryptFailed)?;
    if bytes.len() > MAX_PAGE_BYTES {
        return Err(PageError::EncodedPageTooLarge { bytes: bytes.len() });
    }
    Ok(bytes)
}

/// Decodes page blob bytes, refusing an over-long frame before decoding it.
pub fn decode_page(bytes: &[u8]) -> Result<Page, PageError> {
    if bytes.len() > MAX_PAGE_BYTES {
        return Err(PageError::EncodedPageTooLarge { bytes: bytes.len() });
    }
    let page: Page = postcard::from_bytes(bytes).map_err(|_| PageError::DecryptFailed)?;
    if page.version != PAGE_VERSION {
        return Err(PageError::UnsupportedVersion(page.version));
    }
    Ok(page)
}

/// The page hash: the BLAKE3 hash of the encoded blob bytes.
pub fn page_hash(encoded: &[u8]) -> [u8; 32] {
    *blake3::hash(encoded).as_bytes()
}

fn merkle_leaf(page_hash: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(MERKLE_LEAF_TAG);
    hasher.update(page_hash);
    *hasher.finalize().as_bytes()
}

fn merkle_node(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(MERKLE_NODE_TAG);
    hasher.update(left);
    hasher.update(right);
    *hasher.finalize().as_bytes()
}

/// The Merkle root over a snapshot's page hashes.
///
/// Leaves are tagged page hashes; an interior node hashes its two children; an
/// odd node at any level is carried up unchanged. An empty page list hashes to
/// the tagged empty root.
pub fn merkle_root(page_hashes: &[[u8; 32]]) -> [u8; 32] {
    if page_hashes.is_empty() {
        let mut hasher = blake3::Hasher::new();
        hasher.update(MERKLE_NODE_TAG);
        return *hasher.finalize().as_bytes();
    }
    let mut level: Vec<[u8; 32]> = page_hashes.iter().map(merkle_leaf).collect();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        for pair in level.chunks(2) {
            if let [left, right] = pair {
                next.push(merkle_node(left, right));
            } else if let [only] = pair {
                next.push(*only);
            }
        }
        level = next;
    }
    level[0]
}

/// One page's address inside the snapshot index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRef {
    /// The path bucket.
    pub bucket: u16,
    /// The part of the bucket.
    pub part: u16,
    /// The page hash (its blob address).
    pub hash: [u8; 32],
    /// The encoded page size in bytes.
    pub size: u32,
}

/// The snapshot index: the blob the head's `root` addresses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotIndex {
    /// Always [`SNAPSHOT_INDEX_VERSION`].
    pub version: u8,
    /// The key epoch the pages are encrypted under.
    pub key_epoch: u64,
    /// The Merkle root over the listed page hashes.
    pub merkle_root: [u8; 32],
    /// The page addresses, ordered by `(bucket, part)`.
    pub pages: BoundedVec<PageRef, MAX_PAGES>,
}

impl SnapshotIndex {
    /// Builds an index over `pages`, computing the Merkle root.
    pub fn build(key_epoch: u64, pages: Vec<PageRef>) -> Result<Self, PageError> {
        let hashes: Vec<[u8; 32]> = pages.iter().map(|page| page.hash).collect();
        let merkle_root = merkle_root(&hashes);
        Ok(Self {
            version: SNAPSHOT_INDEX_VERSION,
            key_epoch,
            merkle_root,
            pages: BoundedVec::new(pages)?,
        })
    }

    /// Whether this index's Merkle root matches its pages.
    pub fn verify_root(&self) -> Result<(), PageError> {
        let hashes: Vec<[u8; 32]> = self.pages.as_slice().iter().map(|page| page.hash).collect();
        if merkle_root(&hashes) != self.merkle_root {
            return Err(PageError::RootMismatch);
        }
        Ok(())
    }
}

/// Encodes a snapshot index, refusing anything above [`MAX_INDEX_BYTES`].
pub fn encode_snapshot_index(index: &SnapshotIndex) -> Result<Vec<u8>, PageError> {
    let bytes = postcard::to_stdvec(index).map_err(|_| PageError::DecryptFailed)?;
    if bytes.len() > MAX_INDEX_BYTES {
        return Err(PageError::IndexTooLarge { bytes: bytes.len() });
    }
    Ok(bytes)
}

/// The blob address of a snapshot index: the hash a head's `root` carries.
pub fn snapshot_root(encoded_index: &[u8]) -> [u8; 32] {
    *blake3::hash(encoded_index).as_bytes()
}

/// Decodes and verifies a snapshot index blob.
pub fn decode_snapshot_index(bytes: &[u8]) -> Result<SnapshotIndex, PageError> {
    if bytes.len() > MAX_INDEX_BYTES {
        return Err(PageError::IndexTooLarge { bytes: bytes.len() });
    }
    let index: SnapshotIndex = postcard::from_bytes(bytes).map_err(|_| PageError::DecryptFailed)?;
    if index.version != SNAPSHOT_INDEX_VERSION {
        return Err(PageError::UnsupportedVersion(index.version));
    }
    index.verify_root()?;
    Ok(index)
}

/// One built page with its encoding and hash.
#[derive(Debug, Clone)]
pub struct BuiltPage {
    /// The page bucket.
    pub bucket: u16,
    /// The part of the bucket.
    pub part: u16,
    /// The encrypted page.
    pub page: Page,
    /// The encoded blob bytes.
    pub encoded: Vec<u8>,
    /// The page hash (the blob address).
    pub hash: [u8; 32],
}

fn entry_encoded_size(entry: &ManifestEntry) -> usize {
    postcard::to_stdvec(entry)
        .map(|bytes| bytes.len())
        .unwrap_or(usize::MAX)
}

/// Groups entries into pages, encrypts them and returns the pages ordered by
/// `(bucket, part)`.
///
/// Entries are ordered by path; each entry lands in the bucket its path hashes
/// to. A bucket is split into parts when it would exceed [`MAX_PAGE_ENTRIES`]
/// entries or [`MAX_PAGE_MEANING_BYTES`] of plaintext. An entry in one bucket
/// never changes another bucket's page bytes.
pub fn build_snapshot_pages(
    epoch_key: &SymKey,
    entries: &[ManifestEntry],
) -> Result<Vec<BuiltPage>, PageError> {
    let mut ordered: Vec<&ManifestEntry> = entries.iter().collect();
    ordered.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));

    let mut buckets: Vec<(u16, Vec<ManifestEntry>)> = Vec::new();
    for entry in ordered {
        let bucket = bucket_for_path(entry.path.as_bytes());
        match buckets.iter_mut().find(|(existing, _)| *existing == bucket) {
            Some((_, list)) => list.push(entry.clone()),
            None => buckets.push((bucket, vec![entry.clone()])),
        }
    }
    buckets.sort_by_key(|(bucket, _)| *bucket);

    let mut built = Vec::new();
    for (bucket, list) in buckets {
        let mut part = 0u16;
        let mut index = 0usize;
        while index < list.len() {
            let mut end = index;
            let mut size = 0usize;
            while end < list.len() && end - index < MAX_PAGE_ENTRIES {
                let entry_size = entry_encoded_size(&list[end]);
                if end > index && size.saturating_add(entry_size) > MAX_PAGE_MEANING_BYTES {
                    break;
                }
                size += entry_size;
                end += 1;
            }
            let chunk = &list[index..end];
            let page = encrypt_page(epoch_key, bucket, part, chunk)?;
            let encoded = encode_page(&page)?;
            let hash = page_hash(&encoded);
            built.push(BuiltPage {
                bucket,
                part,
                page,
                encoded,
                hash,
            });
            index = end;
            part = part.saturating_add(1);
        }
    }
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::{
        CiphertextRef, EntryKind, ManifestEntry, PageError, SnapshotIndex, bucket_for_path,
        build_snapshot_pages, decode_page, decode_snapshot_index, decrypt_page,
        encode_snapshot_index, encrypt_page, merkle_root, snapshot_root,
    };
    use crate::key::{SymKey, content_key, plaintext_hash};

    fn reference(seed: u8, size: u64) -> CiphertextRef {
        CiphertextRef {
            hash: [seed; 32],
            size,
        }
    }

    fn file(path: &str, seed: u8, seq: u64) -> ManifestEntry {
        let bytes = [seed; 8];
        let key = content_key(&[3u8; 32], &plaintext_hash(&bytes));
        ManifestEntry::file(
            path.as_bytes().to_vec(),
            bytes.len() as u64,
            Some(1_800_000_000),
            key,
            vec![reference(seed, 24)],
            seq,
        )
        .expect("entry")
    }

    #[test]
    fn unchanged_page_keeps_its_hash_within_an_epoch() {
        let epoch_key: SymKey = [11u8; 32];
        let entries = vec![file("a.txt", 1, 1), file("b.txt", 2, 1)];
        let pages = build_snapshot_pages(&epoch_key, &entries).expect("pages");
        assert_eq!(pages.len(), 2, "two paths hash to distinct buckets");

        let again = build_snapshot_pages(&epoch_key, &entries).expect("pages");
        assert_eq!(pages[0].encoded, again[0].encoded);
        assert_eq!(pages[0].hash, again[0].hash);

        // A new entry in another bucket leaves the first page's bytes alone.
        let mut extended = entries.clone();
        let mut seed = 100u8;
        while bucket_for_path(format!("c{seed}.txt").as_bytes()) == pages[0].bucket {
            seed += 1;
        }
        extended.push(file(&format!("c{seed}.txt"), seed, 2));
        let rebuilt = build_snapshot_pages(&epoch_key, &extended).expect("pages");
        let first = rebuilt
            .iter()
            .find(|page| page.bucket == pages[0].bucket)
            .expect("first bucket");
        assert_eq!(
            first.hash, pages[0].hash,
            "an unchanged page keeps its ciphertext and hash within an epoch"
        );
    }

    #[test]
    fn rotated_page_changes_hash() {
        let old_key: SymKey = [11u8; 32];
        let new_key: SymKey = [12u8; 32];
        let entries = vec![file("a.txt", 1, 1)];
        let old = encrypt_page(&old_key, 7, 0, &entries).expect("page");
        let new = encrypt_page(&new_key, 7, 0, &entries).expect("page");
        assert_ne!(old.meaning, new.meaning);
        let old_encoded = super::encode_page(&old).expect("encode");
        let new_encoded = super::encode_page(&new).expect("encode");
        assert_ne!(old_encoded, new_encoded);
        assert_ne!(
            super::page_hash(&old_encoded),
            super::page_hash(&new_encoded)
        );

        assert_eq!(decrypt_page(&old_key, &old).expect("old").entries.len(), 1);
        assert_eq!(
            decrypt_page(&new_key, &old),
            Err(PageError::DecryptFailed),
            "a rotated key does not open an old page"
        );
        assert!(decrypt_page(&new_key, &new).is_ok());
    }

    #[test]
    fn storage_section_names_every_ciphertext_hash() {
        let epoch_key: SymKey = [11u8; 32];
        let live = file("docs/report.txt", 5, 4);
        let tombstone = ManifestEntry::tombstone(
            b"docs/removed.txt".to_vec(),
            99,
            content_key(&[3u8; 32], &plaintext_hash(b"gone")),
            vec![reference(9, 100)],
            3,
            4,
        )
        .expect("tombstone");
        let page = encrypt_page(&epoch_key, 1, 0, &[live.clone(), tombstone]).expect("page");
        let storage: Vec<[u8; 32]> = page.storage.hashes().copied().collect();
        for entry in [&live] {
            for reference in entry.live_refs() {
                assert!(
                    storage.contains(&reference.hash),
                    "every live ciphertext hash is named in the storage section"
                );
            }
        }
        assert!(
            !storage.contains(&[9u8; 32]),
            "a tombstone's removed version is not part of the storage section"
        );
        let encoded = super::encode_page(&page).expect("encode");
        assert!(
            !encoded
                .windows(b"docs/report.txt".len())
                .any(|window| window == b"docs/report.txt"),
            "the path stays inside the encrypted meaning section"
        );
        let decoded = decode_page(&encoded).expect("decode");
        let plaintext = decrypt_page(&epoch_key, &decoded).expect("decrypt");
        assert_eq!(plaintext.entries.len(), 2);
        assert!(plaintext.entries.as_slice()[1].is_tombstone());
    }

    #[test]
    fn a_written_empty_entry_is_not_a_tombstone() {
        let empty = ManifestEntry::empty_file(
            b"empty.txt".to_vec(),
            None,
            content_key(&[3u8; 32], &plaintext_hash(b"")),
            2,
        )
        .expect("empty");
        assert!(empty.is_written_empty());
        assert!(!empty.is_tombstone());
        assert!(empty.live_refs().is_empty());
        assert!(matches!(empty.kind, EntryKind::File { size: 0, .. }));

        let tombstone = ManifestEntry::tombstone(
            b"empty.txt".to_vec(),
            0,
            content_key(&[3u8; 32], &plaintext_hash(b"")),
            Vec::new(),
            3,
            3,
        )
        .expect("tombstone");
        assert!(tombstone.is_tombstone());
        assert!(!tombstone.is_written_empty());
    }

    #[test]
    fn the_snapshot_index_commits_to_its_pages_and_merkle_root() {
        let epoch_key: SymKey = [11u8; 32];
        let pages = build_snapshot_pages(&epoch_key, &[file("a.txt", 1, 1), file("b.txt", 2, 1)])
            .expect("pages");
        let refs: Vec<super::PageRef> = pages
            .iter()
            .map(|page| super::PageRef {
                bucket: page.bucket,
                part: page.part,
                hash: page.hash,
                size: page.encoded.len() as u32,
            })
            .collect();
        let hashes: Vec<[u8; 32]> = refs.iter().map(|page| page.hash).collect();
        let index = SnapshotIndex::build(0, refs).expect("index");
        assert_eq!(index.merkle_root, merkle_root(&hashes));
        let encoded = encode_snapshot_index(&index).expect("encode");
        assert_eq!(snapshot_root(&encoded), *blake3::hash(&encoded).as_bytes());
        let decoded = decode_snapshot_index(&encoded).expect("decode");
        assert_eq!(decoded, index);

        let mut tampered = index.clone();
        tampered.merkle_root[0] ^= 0xff;
        let tampered_bytes = postcard::to_stdvec(&tampered).expect("encode tampered");
        assert_eq!(
            decode_snapshot_index(&tampered_bytes),
            Err(PageError::RootMismatch)
        );
    }

    /// Prototype 2 (manifest diff at 10 000 and 100 000 files) and prototype 5
    /// (chunked AEAD throughput). Run with `--ignored --nocapture`; the printed
    /// numbers are the evidence for `PAGE_BUCKET_COUNT` and `CHUNK_SIZE`.
    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn prototype_2_and_5_constants_measurement() {
        use std::time::Instant;
        let epoch_key: SymKey = [11u8; 32];
        for count in [10_000usize, 100_000usize] {
            let entries: Vec<ManifestEntry> = (0..count)
                .map(|i| {
                    let path = format!("dir-{}/file-{i:06}.txt", i % 100);
                    let bytes = format!("content-{i}");
                    let key = content_key(&[3u8; 32], &plaintext_hash(bytes.as_bytes()));
                    ManifestEntry::file(
                        path.into_bytes(),
                        bytes.len() as u64,
                        Some(1_800_000_000),
                        key,
                        vec![reference((i % 251) as u8, 2048)],
                        1,
                    )
                    .expect("entry")
                })
                .collect();
            let started = Instant::now();
            let pages = build_snapshot_pages(&epoch_key, &entries).expect("pages");
            let elapsed = started.elapsed();
            let bytes: usize = pages.iter().map(|page| page.encoded.len()).sum();
            let max = pages
                .iter()
                .map(|page| page.encoded.len())
                .max()
                .unwrap_or(0);
            let mut extended = entries.clone();
            let added = ManifestEntry::file(
                b"dir-0/file-new.txt".to_vec(),
                8,
                None,
                content_key(&[3u8; 32], &plaintext_hash(b"new")),
                vec![reference(250, 24)],
                2,
            )
            .expect("entry");
            extended.push(added);
            let started = Instant::now();
            let diff = build_snapshot_pages(&epoch_key, &extended).expect("pages");
            let diff_elapsed = started.elapsed();
            let changed = diff
                .iter()
                .filter(|page| !pages.iter().any(|old| old.hash == page.hash))
                .count();
            println!(
                "prototype 2: files={count} pages={} bytes={bytes} max_page={max} build={elapsed:?} rebuild_with_one_added={diff_elapsed:?} changed_pages={changed}",
                pages.len()
            );
        }
        for chunk_size in [64 * 1024usize, 128 * 1024, 256 * 1024, 1024 * 1024] {
            let plaintext = vec![7u8; 8 * 1024 * 1024];
            let key: SymKey = [5u8; 32];
            let started = Instant::now();
            let mut offset = 0;
            let mut chunks = 0;
            while offset < plaintext.len() {
                let end = (offset + chunk_size).min(plaintext.len());
                let mut hash = blake3::Hasher::new();
                hash.update(&plaintext[offset..end]);
                let _ = hash.finalize();
                offset = end;
                chunks += 1;
            }
            let hash_elapsed = started.elapsed();
            let started = Instant::now();
            let ciphertext = crate::key::encrypt_content(&key, &plaintext).expect("encrypt");
            let encrypt_elapsed = started.elapsed();
            let started = Instant::now();
            let clear = crate::key::decrypt_content(&key, &ciphertext).expect("decrypt");
            let decrypt_elapsed = started.elapsed();
            assert_eq!(clear.len(), plaintext.len());
            println!(
                "prototype 5: bucket_chunk={chunk_size} chunks={chunks} hash={hash_elapsed:?} encrypt_8MiB={encrypt_elapsed:?} decrypt_8MiB={decrypt_elapsed:?}"
            );
        }
    }
}
