//! The sequencer: snapshots, signed heads, history retention and compaction.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::SeekFrom;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use iroh::SecretKey;
use iroh_blobs::Hash;
use iroh_blobs::api::TempTag;
use kinhive_protocol::{
    CHUNK_SIZE, CiphertextRef, ContentSealer, EntryKind, ManifestEntry, SnapshotIndex, SymKey,
    build_snapshot_pages, content_key, decode_page, decode_snapshot_index, decrypt_page,
    encode_snapshot_index, page_hash, snapshot_root,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::AppState;
use crate::domain::space_v2_reducer::V2Event;
use crate::store::ticket_store::SqliteTicketStore;

use super::{PageSet, SpaceV2Service, read_blob, sign_owner_head, store_blob};

/// One file of a desired snapshot: the sequencer's input.
///
/// The plaintext lives at `source` on disk and is streamed a chunk at a time;
/// the sequencer never holds a whole file in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotFile {
    pub path: String,
    pub source: PathBuf,
    pub mtime_secs: Option<u64>,
}

/// The outcome of one sequencing pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceOutcome {
    /// Whether a new head was signed (false when nothing changed).
    pub sequenced: bool,
    /// The head sequence number after the pass.
    pub seq: u64,
}

/// What a repeated scan of one root carries from pass to pass.
///
/// A file whose length and modification time still match `known` is not read
/// again, so an idle pass costs one `stat` per file instead of a full hash.
#[derive(Debug, Default)]
pub(crate) struct ScanMemory {
    /// Fingerprints of the files as the newest head names them.
    pub(crate) known: HashMap<String, FileFingerprint>,
    /// Paths this scan could not read: whatever the previous snapshot holds at
    /// or below them is carried over, never turned into a tombstone.
    pub(crate) unreadable: Vec<String>,
    /// Files this pass could not seal; they keep their previous entry.
    pub(crate) skipped: Vec<String>,
}

impl ScanMemory {
    fn covers_unreadable(&self, path: &str) -> bool {
        self.unreadable.iter().any(|prefix| {
            path.strip_prefix(prefix.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }
}

/// One file's content, hashed and sealed before the head-signing lock is taken.
enum PreparedFile {
    /// The previous snapshot already names this exact content.
    Unchanged(ManifestEntry),
    Sealed {
        size: u64,
        mtime_secs: Option<u64>,
        key: SymKey,
        ciphertexts: Vec<CiphertextRef>,
    },
}

/// Content blobs sealed by a pass that has not signed its head yet.
///
/// Dropping it with hashes left means the pass was cancelled (its watcher stopped),
/// so the blobs are staged for reclaim from a task of their own.
struct SealedBlobs {
    state: Arc<AppState>,
    space_id: String,
    hashes: Vec<[u8; 32]>,
}

impl SealedBlobs {
    async fn stage(mut self) {
        for hash in std::mem::take(&mut self.hashes) {
            discard_content_blob(&self.state, &self.space_id, hash).await;
        }
    }
}

impl Drop for SealedBlobs {
    fn drop(&mut self) {
        let hashes = std::mem::take(&mut self.hashes);
        if hashes.is_empty() {
            return;
        }
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let (state, space_id) = (self.state.clone(), std::mem::take(&mut self.space_id));
            runtime.spawn(async move {
                for hash in hashes {
                    discard_content_blob(&state, &space_id, hash).await;
                }
            });
        }
    }
}

/// Runtime state that follows a rotated head; cached only after the head's
/// events are appended.
pub struct RotationApply {
    pub seq: u64,
    pub page_set: PageSet,
    pub pages: Vec<([u8; 32], u16, u16)>,
    pub entries: BTreeMap<String, ManifestEntry>,
    pub last_rotation_at: u64,
}

impl SpaceV2Service {
    /// Caches the runtime of a rotation after its events were appended.
    pub(crate) fn apply_rotation(&self, space_id: &str, apply: RotationApply) {
        self.with_space(space_id, |slot| {
            slot.runtime.entries = apply.entries;
            slot.runtime.entries_loaded = true;
            slot.runtime.page_sets.insert(apply.seq, apply.page_set);
            for (hash, bucket, part) in apply.pages {
                slot.runtime.pages.insert(hash, (bucket, part));
            }
            slot.runtime.last_rotation_at = apply.last_rotation_at;
        });
    }

    /// Rebuilds the owner-side runtime of every owned, non-purged, non-removed
    /// v2 Space from its retained heads and the blob store; run before the
    /// node accepts connections.
    pub async fn rebuild_owner_runtime(
        state: &Arc<AppState>,
        removed: &BTreeSet<String>,
    ) -> Result<()> {
        let spaces: Vec<(String, String)> = state
            .space_v2
            .spaces_snapshot()
            .into_iter()
            .filter(|(id, space)| {
                state.space_v2.is_owner(id)
                    && !removed.contains(id)
                    && !space.state.purged
                    && space.state.is_v2()
            })
            .map(|(id, space)| (id, space.state.name))
            .collect();
        for (space_id, name) in spaces {
            Self::rebuild_owner_space(state, &space_id)
                .await
                .with_context(|| {
                    format!(
                        "cannot start: the owned Space {name:?} ({space_id}) cannot be loaded. \
                         Restore the whole data directory from one backup, or \
                         give the Space up: move {} out of the way, start again and remove the \
                         Space",
                        state.space_v2.keys.path_for(&space_id).display()
                    )
                })?;
        }
        Ok(())
    }

    async fn rebuild_owner_space(state: &Arc<AppState>, space_id: &str) -> Result<()> {
        let service = &state.space_v2;
        let projected = service
            .space_state(space_id)
            .await?
            .ok_or_else(|| anyhow!("space {space_id} has no v2 state"))?;
        let keys = service
            .keys
            .load_space(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no owner key material"))?;
        let checkpoint = projected.compaction_checkpoint.unwrap_or(0);
        let mut page_sets: BTreeMap<u64, PageSet> = BTreeMap::new();
        let mut pages: BTreeMap<[u8; 32], (u16, u16)> = BTreeMap::new();
        let mut hashes: BTreeSet<[u8; 32]> = BTreeSet::new();
        for head in projected
            .heads
            .iter()
            .filter(|head| head.body().seq >= checkpoint)
        {
            let root = head.body().root;
            let stored = read_blob(state, &root)
                .await
                .with_context(|| format!("snapshot index {} is unreadable", hex::encode(root)))?;
            let Some(index_bytes) = stored else {
                bail!(
                    "snapshot index {} is missing from the store; refusing to serve {space_id}",
                    hex::encode(root)
                );
            };
            hashes.insert(root);
            let index = decode_snapshot_index(&index_bytes)
                .with_context(|| format!("snapshot index {} is unreadable", hex::encode(root)))?;
            let mut content_refs: BTreeSet<[u8; 32]> = BTreeSet::new();
            for page_ref in index.pages.as_slice() {
                let stored = read_blob(state, &page_ref.hash).await.with_context(|| {
                    format!("snapshot page {} is unreadable", hex::encode(page_ref.hash))
                })?;
                let Some(page_bytes) = stored else {
                    bail!(
                        "snapshot page {} is missing from the store; refusing to serve {space_id}",
                        hex::encode(page_ref.hash)
                    );
                };
                let page = decode_page(&page_bytes).with_context(|| {
                    format!("snapshot page {} is unreadable", hex::encode(page_ref.hash))
                })?;
                if page_hash(&page_bytes) != page_ref.hash {
                    bail!(
                        "snapshot page {} does not match its hash",
                        hex::encode(page_ref.hash)
                    );
                }
                for hash in page.storage.hashes() {
                    content_refs.insert(*hash);
                }
                hashes.insert(page_ref.hash);
                pages.insert(page_ref.hash, (page_ref.bucket, page_ref.part));
            }
            hashes.extend(content_refs.iter().copied());
            page_sets.insert(
                head.body().seq,
                PageSet {
                    pages: index.pages.as_slice().to_vec(),
                    content_refs: content_refs.into_iter().collect(),
                    key_epoch: index.key_epoch,
                },
            );
        }
        let entries = ensure_owner_entries(state, space_id, &projected, &keys).await?;
        service.with_space(space_id, |slot| {
            slot.runtime.entries = entries;
            slot.runtime.entries_loaded = true;
            slot.runtime.page_sets = page_sets;
            slot.runtime.pages = pages;
        });
        let batch: Vec<Hash> = hashes.into_iter().map(Hash::from).collect();
        state
            .blob_share_index
            .register_batch(&batch, space_id)
            .await;
        Ok(())
    }

    /// Turns a full desired file set into the next snapshot and signs one head.
    ///
    /// Paths absent from `files` that the previous snapshot holds become
    /// tombstones; a path with empty content becomes a written-empty entry (a
    /// present file with no blob), never a tombstone. An unchanged snapshot
    /// signs nothing: one head per sequenced change.
    ///
    /// A pass that fails after sealing content leaves those blobs unreferenced;
    /// they are staged for reclaim so a later sweep can free them.
    pub async fn sequence_snapshot(
        state: &Arc<AppState>,
        space_id: &str,
        files: &[SnapshotFile],
        now: u64,
    ) -> Result<SequenceOutcome> {
        Self::sequence_files(state, space_id, files, now, None).await
    }

    /// Like [`Self::sequence_snapshot`] for a repeated scan of a live root: a
    /// file that cannot be sealed keeps its previous entry and lands in
    /// [`ScanMemory::skipped`] instead of failing the pass.
    pub(crate) async fn sequence_scan(
        state: &Arc<AppState>,
        space_id: &str,
        files: &[SnapshotFile],
        memory: &mut ScanMemory,
        now: u64,
    ) -> Result<SequenceOutcome> {
        Self::sequence_files(state, space_id, files, now, Some(memory)).await
    }

    async fn sequence_files(
        state: &Arc<AppState>,
        space_id: &str,
        files: &[SnapshotFile],
        now: u64,
        memory: Option<&mut ScanMemory>,
    ) -> Result<SequenceOutcome> {
        let mut sealed = SealedBlobs {
            state: state.clone(),
            space_id: space_id.to_owned(),
            hashes: Vec::new(),
        };
        let outcome =
            Self::sequence_snapshot_pass(state, space_id, files, now, memory, &mut sealed).await;
        if outcome.is_ok() {
            sealed.hashes.clear();
        } else {
            sealed.stage().await;
        }
        outcome
    }

    async fn sequence_snapshot_pass(
        state: &Arc<AppState>,
        space_id: &str,
        files: &[SnapshotFile],
        now: u64,
        mut memory: Option<&mut ScanMemory>,
        sealed: &mut SealedBlobs,
    ) -> Result<SequenceOutcome> {
        let service = &state.space_v2;
        // Held until the head is emitted and its page set cached, so a reclaim
        // sweep cannot collect a fresh blob that nothing references yet.
        let mut held_tags: Vec<TempTag> = Vec::new();
        let keys = service
            .keys
            .load_space(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no owner key material"))?;

        // Hashing and sealing run without the sequencer lock: a revocation
        // takes the same lock and must not wait for a large file.
        let projected = service
            .space_state(space_id)
            .await?
            .ok_or_else(|| anyhow!("space {space_id} has no v2 state"))?;
        if projected.purged {
            bail!("space {space_id} is purged");
        }
        let before = ensure_owner_entries(state, space_id, &projected, &keys).await?;
        let mut prepared: BTreeMap<String, PreparedFile> = BTreeMap::new();
        let mut fingerprints: HashMap<String, FileFingerprint> = HashMap::new();
        let mut skipped: Vec<String> = Vec::new();
        for file in files {
            let known = memory
                .as_deref()
                .and_then(|memory| memory.known.get(&file.path))
                .copied();
            match prepare_file(
                state,
                space_id,
                file,
                before.get(&file.path),
                known,
                &keys.space_secret,
                sealed,
                &mut held_tags,
            )
            .await
            {
                Ok((ready, fingerprint)) => {
                    prepared.insert(file.path.clone(), ready);
                    fingerprints.insert(file.path.clone(), fingerprint);
                }
                Err(err) if memory.is_some() => {
                    tracing::warn!(
                        space_id = %space_id,
                        path = %file.path,
                        error = %format!("{err:#}"),
                        "file not published in this pass"
                    );
                    skipped.push(file.path.clone());
                }
                Err(err) => return Err(err),
            }
        }

        let _guard = service.lock_sequencer(space_id).await;
        // Read again under the lock: a rotation may have signed a head and
        // added an epoch key meanwhile.
        let keys = service
            .keys
            .load_space(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no owner key material"))?;
        let projected = service
            .space_state(space_id)
            .await?
            .ok_or_else(|| anyhow!("space {space_id} has no v2 state"))?;
        if projected.purged {
            bail!("space {space_id} is purged");
        }
        let latest = projected
            .latest_head()
            .cloned()
            .ok_or_else(|| anyhow!("space {space_id} has no head"))?;
        let (epoch_key, epoch) = current_epoch_key(&keys, &projected)?;
        let device = state.endpoint.secret_key().clone();

        let previous = ensure_owner_entries(state, space_id, &projected, &keys).await?;
        let seq = latest.body().seq + 1;
        let mut next: BTreeMap<String, ManifestEntry> = BTreeMap::new();
        for (path, ready) in prepared {
            let entry = ready.into_entry(&path, previous.get(&path), seq)?;
            next.insert(path, entry);
        }
        if let Some(memory) = memory.as_deref() {
            for (path, entry) in &previous {
                if !next.contains_key(path)
                    && (skipped.contains(path) || memory.covers_unreadable(path))
                {
                    next.insert(path.clone(), entry.clone());
                }
            }
        }

        for (path, entry) in &previous {
            if next.contains_key(path) {
                continue;
            }
            match &entry.kind {
                EntryKind::File {
                    size,
                    content_key: last_key,
                    ciphertexts,
                    ..
                } => {
                    next.insert(
                        path.clone(),
                        ManifestEntry::tombstone(
                            path.as_bytes().to_vec(),
                            *size,
                            *last_key,
                            ciphertexts.as_slice().to_vec(),
                            seq,
                            seq,
                        )?,
                    );
                }
                EntryKind::Tombstone { .. } => {
                    next.insert(path.clone(), entry.clone());
                }
            }
        }

        if next == previous {
            if let Some(memory) = memory.as_deref_mut() {
                memory.known = fingerprints;
                memory.skipped = skipped;
            }
            return Ok(SequenceOutcome {
                sequenced: false,
                seq: latest.body().seq,
            });
        }

        let entries: Vec<ManifestEntry> = next.values().cloned().collect();
        let built = build_snapshot_pages(&epoch_key, &entries)?;
        let mut page_refs = Vec::with_capacity(built.len());
        let mut content_refs: BTreeSet<[u8; 32]> = BTreeSet::new();
        for page in &built {
            let (stored, page_tag) = store_blob(state, space_id, page.encoded.clone()).await?;
            held_tags.push(page_tag);
            if stored != page.hash {
                bail!("page hash mismatch while storing a snapshot page");
            }
            for hash in page.page.storage.hashes() {
                content_refs.insert(*hash);
            }
            page_refs.push(kinhive_protocol::PageRef {
                bucket: page.bucket,
                part: page.part,
                hash: page.hash,
                size: page.encoded.len() as u32,
            });
        }
        let index = SnapshotIndex::build(epoch, page_refs)?;
        let index_bytes = encode_snapshot_index(&index)?;
        let (root, index_tag) = store_blob(state, space_id, index_bytes).await?;
        held_tags.push(index_tag);
        if snapshot_root(&encode_snapshot_index(&index)?) != root {
            bail!("snapshot root mismatch");
        }

        let term_certificate = projected
            .term_certificate
            .as_ref()
            .ok_or_else(|| anyhow!("space {space_id} has no term certificate"))?;
        let device_certificate = projected
            .device_certificate
            .as_ref()
            .ok_or_else(|| anyhow!("space {space_id} has no device certificate"))?;
        let k_secret = keys.k_secret.clone();
        let space_key = space_id.parse::<kinhive_protocol::SpaceId>()?;
        let head = sign_owner_head(
            &k_secret,
            &device,
            &space_key,
            term_certificate,
            device_certificate,
            term_certificate.body().term,
            epoch,
            seq,
            root,
            Some(latest.hash()),
            now,
            None,
            projected.denied_grants(),
            projected.denied_nodes(),
        )?;

        service
            .emit(space_id, &[V2Event::HeadSigned { head }])
            .await?;
        service.with_space(space_id, |slot| {
            slot.runtime.entries = next;
            slot.runtime.entries_loaded = true;
            slot.runtime.page_sets.insert(
                seq,
                PageSet {
                    pages: index.pages.as_slice().to_vec(),
                    content_refs: content_refs.into_iter().collect(),
                    key_epoch: epoch,
                },
            );
            for page in &built {
                slot.runtime
                    .pages
                    .insert(page.hash, (page.bucket, page.part));
            }
        });
        if let Some(memory) = memory {
            memory.known = fingerprints;
            memory.skipped = skipped;
        }
        Ok(SequenceOutcome {
            sequenced: true,
            seq,
        })
    }

    /// Compaction to `checkpoint_seq`: drops page sets of heads older than the
    /// checkpoint and keeps every head.
    pub async fn compact(
        &self,
        state: &Arc<AppState>,
        space_id: &str,
        checkpoint_seq: u64,
    ) -> Result<usize> {
        let _guard = state.space_v2.lock_sequencer(space_id).await;
        let projected = self
            .space_state(space_id)
            .await?
            .ok_or_else(|| anyhow!("space {space_id} has no v2 state"))?;
        if !projected
            .heads
            .iter()
            .any(|head| head.body().seq == checkpoint_seq)
        {
            bail!("checkpoint head {checkpoint_seq} does not exist");
        }
        if projected
            .latest_head()
            .is_some_and(|head| head.body().seq > 0)
            && self
                .space(space_id)
                .is_none_or(|space| space.runtime.page_sets.is_empty())
        {
            bail!("space {space_id} runtime is not rebuilt; refusing to compact");
        }
        let (dropped, dropped_hashes) = self.with_space(space_id, |slot| {
            let before = slot.runtime.page_sets.len();
            let mut dropped_hashes: Vec<[u8; 32]> = Vec::new();
            for (seq, set) in &slot.runtime.page_sets {
                if *seq < checkpoint_seq {
                    dropped_hashes.extend(set.content_refs.iter().copied());
                    dropped_hashes.extend(set.pages.iter().map(|page| page.hash));
                }
            }
            slot.runtime
                .page_sets
                .retain(|seq, _| *seq >= checkpoint_seq);
            let retained: BTreeSet<[u8; 32]> = slot
                .runtime
                .page_sets
                .values()
                .flat_map(|set| {
                    set.content_refs
                        .iter()
                        .copied()
                        .chain(set.pages.iter().map(|page| page.hash))
                })
                .collect();
            let count = before - slot.runtime.page_sets.len();
            let mut to_stage: BTreeSet<[u8; 32]> = dropped_hashes.into_iter().collect();
            to_stage.retain(|hash| !retained.contains(hash));
            (count, to_stage.into_iter().collect::<Vec<_>>())
        });
        self.emit(space_id, &[V2Event::Compacted { checkpoint_seq }])
            .await?;
        // The bytes only the dropped page sets referenced become reclaim
        // candidates (A.3); anything a retained set still names stays.
        if !dropped_hashes.is_empty() {
            self.stage_release(state, space_id, &dropped_hashes).await?;
        }

        // Drop epoch keys no retained page set uses (P-CAP-23).
        if let Ok(Some(keys)) = self.keys.load_space(space_id) {
            let retained_epochs: BTreeSet<u64> = self
                .space(space_id)
                .map(|space| {
                    space
                        .runtime
                        .page_sets
                        .values()
                        .map(|set| set.key_epoch)
                        .collect()
                })
                .unwrap_or_default();
            let head_epoch = projected
                .latest_head()
                .map(|head| head.body().key_epoch)
                .ok_or_else(|| anyhow!("space {space_id} has no signed head"))?;
            for epoch in keys.epoch_keys.keys() {
                if *epoch != head_epoch && !retained_epochs.contains(epoch) {
                    let _ = self.keys.remove_epoch_key(space_id, *epoch);
                }
            }
        }
        let _ = state;
        Ok(dropped)
    }

    /// Purge (crypto-shredding): destroys the Space secret and every epoch key
    /// and records the purge.
    pub async fn purge(&self, space_id: &str) -> Result<()> {
        let _guard = self.lock_sequencer(space_id).await;
        let projected = self
            .space_state(space_id)
            .await?
            .ok_or_else(|| anyhow!("space {space_id} has no v2 state"))?;
        let epochs = projected.key_epochs.clone();
        self.keys.purge(space_id)?;
        self.emit(space_id, &[V2Event::Purged { epochs }]).await?;
        self.with_space(space_id, |slot| {
            slot.runtime.epoch_keys.clear();
            slot.runtime.entries.clear();
            slot.runtime.entries_loaded = false;
        });
        Ok(())
    }

    /// Re-encrypts the current snapshot under a fresh epoch key and signs the
    /// next head carrying the updated deny registers.
    ///
    /// Returns the events to append; the caller emits them in its own batch, so
    /// a Read-revocation rotation lands in the same `emit_strict` batch as the
    /// grant's deny entry.
    pub(crate) async fn rotation_events(
        state: &AppState,
        space_id: &str,
        cause: &str,
        extra_denied_grants: Vec<[u8; 16]>,
        extra_denied_nodes: Vec<[u8; 32]>,
        now: u64,
    ) -> Result<(Vec<V2Event>, RotationApply, Vec<TempTag>)> {
        let service = &state.space_v2;
        // Held until the caller emits the rotation and caches its page set.
        let mut held_tags: Vec<TempTag> = Vec::new();
        let keys = service
            .keys
            .load_space(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no owner key material"))?;
        let projected = service
            .space_state(space_id)
            .await?
            .ok_or_else(|| anyhow!("space {space_id} has no v2 state"))?;
        if projected.purged {
            bail!("space {space_id} is purged");
        }
        let latest = projected
            .latest_head()
            .cloned()
            .ok_or_else(|| anyhow!("space {space_id} has no head"))?;
        let (_epoch_key, epoch) = current_epoch_key(&keys, &projected)?;
        let new_epoch = epoch + 1;
        let new_key = super::random_key();

        let entries_map = ensure_owner_entries(state, space_id, &projected, &keys).await?;
        let entries: Vec<ManifestEntry> = entries_map.values().cloned().collect();
        let built = build_snapshot_pages(&new_key, &entries)?;
        let mut page_refs = Vec::with_capacity(built.len());
        let mut content_refs: BTreeSet<[u8; 32]> = BTreeSet::new();
        for page in &built {
            let (stored, page_tag) = store_blob(state, space_id, page.encoded.clone()).await?;
            held_tags.push(page_tag);
            if stored != page.hash {
                bail!("page hash mismatch while storing rotated pages");
            }
            for hash in page.page.storage.hashes() {
                content_refs.insert(*hash);
            }
            page_refs.push(kinhive_protocol::PageRef {
                bucket: page.bucket,
                part: page.part,
                hash: page.hash,
                size: page.encoded.len() as u32,
            });
        }
        let index = SnapshotIndex::build(new_epoch, page_refs)?;
        let index_bytes = encode_snapshot_index(&index)?;
        let (root, index_tag) = store_blob(state, space_id, index_bytes).await?;
        held_tags.push(index_tag);
        let seq = latest.body().seq + 1;

        let (denied_grants, denied_nodes) = next_deny_registers(
            &state.ticket_store,
            space_id,
            &projected,
            &extra_denied_grants,
            &extra_denied_nodes,
            now,
        )
        .await?;

        let device = state.endpoint.secret_key().clone();
        let term_certificate = projected
            .term_certificate
            .as_ref()
            .ok_or_else(|| anyhow!("space {space_id} has no term certificate"))?;
        let device_certificate = projected
            .device_certificate
            .as_ref()
            .ok_or_else(|| anyhow!("space {space_id} has no device certificate"))?;
        let space_key = space_id.parse::<kinhive_protocol::SpaceId>()?;
        let head = sign_owner_head(
            &keys.k_secret,
            &device,
            &space_key,
            term_certificate,
            device_certificate,
            term_certificate.body().term,
            new_epoch,
            seq,
            root,
            Some(latest.hash()),
            now,
            latest.body().envelopes,
            denied_grants,
            denied_nodes,
        )?;

        let events = vec![
            V2Event::KeyEpochCreated {
                epoch: new_epoch,
                cause: cause.to_owned(),
            },
            V2Event::HeadSigned { head: head.clone() },
        ];
        let apply = RotationApply {
            seq,
            page_set: PageSet {
                pages: index.pages.as_slice().to_vec(),
                content_refs: content_refs.into_iter().collect(),
                key_epoch: new_epoch,
            },
            pages: built
                .iter()
                .map(|page| (page.hash, page.bucket, page.part))
                .collect(),
            entries: entries_map,
            last_rotation_at: now,
        };
        // The new epoch key lands right before the events are handed out: the
        // head names it, so a release can serve it the moment the head exists.
        service.keys.stage_epoch_key(space_id, new_epoch, new_key)?;
        Ok((events, apply, held_tags))
    }

    /// Rotates the epoch and emits the rotation.
    pub async fn rotate_epoch(
        state: &AppState,
        space_id: &str,
        cause: &str,
        now: u64,
    ) -> Result<u64> {
        let _guard = state.space_v2.lock_sequencer(space_id).await;
        let (events, apply, _held_tags) =
            Self::rotation_events(state, space_id, cause, Vec::new(), Vec::new(), now).await?;
        if let Err(err) = state.space_v2.emit(space_id, &events).await {
            let _ = state
                .space_v2
                .keys
                .remove_epoch_key(space_id, apply.page_set.key_epoch);
            return Err(err);
        }
        state.space_v2.apply_rotation(space_id, apply);
        let epoch = events
            .iter()
            .find_map(|event| match event {
                V2Event::KeyEpochCreated { epoch, .. } => Some(*epoch),
                _ => None,
            })
            .ok_or_else(|| anyhow!("rotation produced no epoch"))?;
        Ok(epoch)
    }

    /// Signs a new head carrying updated deny registers without rotating the
    /// key epoch (a Fetch-only grant removal).
    pub(crate) async fn deny_update_events(
        state: &AppState,
        space_id: &str,
        extra_denied_grants: Vec<[u8; 16]>,
        extra_denied_nodes: Vec<[u8; 32]>,
        now: u64,
    ) -> Result<Vec<V2Event>> {
        Self::deny_update_events_with(
            &state.space_v2,
            &state.ticket_store,
            state.endpoint.secret_key(),
            space_id,
            extra_denied_grants,
            extra_denied_nodes,
            now,
        )
        .await
    }

    /// Like [`Self::deny_update_events`], for callers holding the service, the
    /// ticket store and the signing device instead of the full state.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn deny_update_events_with(
        service: &SpaceV2Service,
        store: &SqliteTicketStore,
        device: &SecretKey,
        space_id: &str,
        extra_denied_grants: Vec<[u8; 16]>,
        extra_denied_nodes: Vec<[u8; 32]>,
        now: u64,
    ) -> Result<Vec<V2Event>> {
        let keys = service
            .keys
            .load_space(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no owner key material"))?;
        let projected = service
            .space_state(space_id)
            .await?
            .ok_or_else(|| anyhow!("space {space_id} has no v2 state"))?;
        let latest = projected
            .latest_head()
            .cloned()
            .ok_or_else(|| anyhow!("space {space_id} has no head"))?;
        let (denied_grants, denied_nodes) = next_deny_registers(
            store,
            space_id,
            &projected,
            &extra_denied_grants,
            &extra_denied_nodes,
            now,
        )
        .await?;
        if denied_grants == projected.denied_grants() && denied_nodes == projected.denied_nodes() {
            return Ok(Vec::new());
        }
        let seq = latest.body().seq + 1;
        let term_certificate = projected
            .term_certificate
            .as_ref()
            .ok_or_else(|| anyhow!("space {space_id} has no term certificate"))?;
        let device_certificate = projected
            .device_certificate
            .as_ref()
            .ok_or_else(|| anyhow!("space {space_id} has no device certificate"))?;
        let space_key = space_id.parse::<kinhive_protocol::SpaceId>()?;
        let head = sign_owner_head(
            &keys.k_secret,
            device,
            &space_key,
            term_certificate,
            device_certificate,
            term_certificate.body().term,
            latest.body().key_epoch,
            seq,
            latest.body().root,
            Some(latest.hash()),
            now,
            latest.body().envelopes,
            denied_grants,
            denied_nodes,
        )
        .with_context(|| {
            format!(
                "deny register full: {} denied grants and {} denied nodes exceed the head limit",
                projected.denied_grants().len(),
                projected.denied_nodes().len()
            )
        })?;
        let previous_set = service
            .space(space_id)
            .and_then(|space| {
                space
                    .runtime
                    .page_sets
                    .get(&latest.body().seq)
                    .cloned()
                    .or_else(|| space.runtime.page_sets.values().next_back().cloned())
            })
            .unwrap_or_default();
        service.with_space(space_id, |slot| {
            slot.runtime.page_sets.insert(seq, previous_set);
        });
        Ok(vec![V2Event::HeadSigned { head }])
    }

    /// Clears `node` from the byte-plane deny register when a fresh grant
    /// makes it a holder again: signs a deny-update head without its hash
    /// before the new window is delivered.
    pub async fn readmit_node(
        service: &SpaceV2Service,
        store: &SqliteTicketStore,
        device: &SecretKey,
        space_id: &str,
        node: iroh::EndpointId,
        now: u64,
    ) -> Result<()> {
        let _guard = service.lock_sequencer(space_id).await;
        let Some(projected) = service.space_state(space_id).await? else {
            return Ok(());
        };
        let Ok(space_key) = space_id.parse::<kinhive_protocol::SpaceId>() else {
            return Ok(());
        };
        let hash = kinhive_protocol::deny_node_hash(&space_key, &node);
        if !projected.denied_nodes().contains(&hash) {
            return Ok(());
        }
        let events = Self::deny_update_events_with(
            service,
            store,
            device,
            space_id,
            Vec::new(),
            Vec::new(),
            now,
        )
        .await?;
        service.emit(space_id, &events).await?;
        Ok(())
    }

    /// Every content hash the owned v2 live sets protect.
    ///
    /// The sequencer's live set is the content references of every retained
    /// page set (history, until compaction); a serving holder's is the
    /// references of its newest snapshot; a non-serving holder protects nothing
    /// once its destination write is verified. `document_hashes` is not read:
    /// the v2 live set is built from manifest content references alone.
    pub fn live_content_hashes(&self) -> HashSet<Hash> {
        let mut hashes = HashSet::new();
        let spaces = self.spaces_snapshot();
        for (space_id, space) in spaces {
            if self.is_owner(&space_id) {
                for set in space.runtime.page_sets.values() {
                    for hash in &set.content_refs {
                        hashes.insert(Hash::from(*hash));
                    }
                }
            } else if space.runtime.fetch_only {
                // A Fetch-only holder protects the ciphertext it mirrors: its
                // page sets, page hashes and the snapshot index root.
                for set in space.runtime.page_sets.values() {
                    for hash in &set.content_refs {
                        hashes.insert(Hash::from(*hash));
                    }
                    for page in &set.pages {
                        hashes.insert(Hash::from(page.hash));
                    }
                }
                if let Some(head) = &space.runtime.held_head {
                    hashes.insert(Hash::from(head.body().root));
                }
            } else if space.state.serving {
                for entry in space.runtime.entries.values() {
                    for reference in entry.live_refs() {
                        hashes.insert(Hash::from(reference.hash));
                    }
                }
            }
        }
        hashes
    }
}

/// Length and modification time of an open file, captured before hashing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileFingerprint {
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl FileFingerprint {
    fn of(metadata: &std::fs::Metadata) -> Self {
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        }
    }
}

async fn fingerprint(file: &tokio::fs::File) -> Result<FileFingerprint> {
    Ok(FileFingerprint::of(&file.metadata().await?))
}

impl PreparedFile {
    /// The manifest entry of this content in the snapshot of head `seq`.
    fn into_entry(
        self,
        path: &str,
        previous: Option<&ManifestEntry>,
        seq: u64,
    ) -> Result<ManifestEntry> {
        let (size, mtime_secs, key, ciphertexts) = match self {
            Self::Unchanged(entry) if previous == Some(&entry) => return Ok(entry),
            Self::Unchanged(entry) => match entry.kind {
                EntryKind::File {
                    size,
                    mtime_secs,
                    content_key,
                    ciphertexts,
                } => (
                    size,
                    mtime_secs,
                    content_key,
                    ciphertexts.as_slice().to_vec(),
                ),
                EntryKind::Tombstone { .. } => bail!("{path}: a tombstone is not file content"),
            },
            Self::Sealed {
                size,
                mtime_secs,
                key,
                ciphertexts,
            } => (size, mtime_secs, key, ciphertexts),
        };
        let path = path.as_bytes().to_vec();
        Ok(if size == 0 {
            ManifestEntry::empty_file(path, mtime_secs, key, seq)?
        } else {
            ManifestEntry::file(path, size, mtime_secs, key, ciphertexts, seq)?
        })
    }
}

/// Hashes one file and seals its content unless `previous` already names it.
///
/// `known` is the fingerprint the previous entry was read at: while it still
/// matches, the file is not opened.
#[allow(clippy::too_many_arguments)]
async fn prepare_file(
    state: &Arc<AppState>,
    space_id: &str,
    file: &SnapshotFile,
    previous: Option<&ManifestEntry>,
    known: Option<FileFingerprint>,
    space_secret: &SymKey,
    sealed: &mut SealedBlobs,
    held_tags: &mut Vec<TempTag>,
) -> Result<(PreparedFile, FileFingerprint)> {
    let published = previous.and_then(|entry| match &entry.kind {
        EntryKind::File {
            size,
            mtime_secs,
            content_key,
            ..
        } => Some((entry, *size, *mtime_secs, *content_key)),
        EntryKind::Tombstone { .. } => None,
    });
    if let Some(known) = known
        && known.modified.is_some()
        && let Some((entry, size, mtime_secs, _)) = published
        && size == known.len
        && mtime_secs == file.mtime_secs
    {
        let metadata = tokio::fs::metadata(&file.source)
            .await
            .with_context(|| format!("stat {} while sequencing", file.source.display()))?;
        if FileFingerprint::of(&metadata) == known {
            return Ok((PreparedFile::Unchanged(entry.clone()), known));
        }
    }

    let mut source = tokio::fs::File::open(&file.source)
        .await
        .with_context(|| format!("open {} while sequencing", file.source.display()))?;
    let before = fingerprint(&source).await?;
    let (read, plaintext_hash) = hash_stream(&mut source).await?;
    if read != before.len {
        bail!(
            "{} changed while it was hashed for sequencing",
            file.source.display()
        );
    }
    if fingerprint(&source).await? != before {
        bail!("{} changed while it was hashed", file.source.display());
    }
    let size = before.len;
    let key = content_key(space_secret, &plaintext_hash);
    if let Some((entry, previous_size, mtime_secs, previous_key)) = published
        && previous_size == size
        && previous_key == key
        && mtime_secs == file.mtime_secs
    {
        return Ok((PreparedFile::Unchanged(entry.clone()), before));
    }
    let mut ciphertexts = Vec::new();
    if size > 0 {
        source.seek(SeekFrom::Start(0)).await?;
        let (hash, ciphertext_len, content_tag) =
            store_encrypted_content(state, space_id, source, &key, size, &plaintext_hash, before)
                .await
                .with_context(|| format!("seal {}", file.source.display()))?;
        sealed.hashes.push(hash);
        held_tags.push(content_tag);
        ciphertexts.push(CiphertextRef {
            hash,
            size: ciphertext_len,
        });
    }
    Ok((
        PreparedFile::Sealed {
            size,
            mtime_secs: file.mtime_secs,
            key,
            ciphertexts,
        },
        before,
    ))
}

/// Streams the open file from its current position to EOF through blake3.
async fn hash_stream(file: &mut tokio::fs::File) -> Result<(u64, [u8; 32])> {
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buf).await?;
        if read == 0 {
            break;
        }
        total += read as u64;
        hasher.update(&buf[..read]);
    }
    Ok((total, *hasher.finalize().as_bytes()))
}

/// Seals `source` (open at its start, `total_len` bytes) chunk by chunk
/// straight into the blob store; returns the ciphertext blob hash and length.
///
/// The content key is derived from the plaintext hash, so the import is
/// aborted unless the file still hashes to `plaintext_hash` and keeps the
/// `before` fingerprint when its last chunk is read.
async fn store_encrypted_content(
    state: &Arc<AppState>,
    space_id: &str,
    source: tokio::fs::File,
    key: &SymKey,
    total_len: u64,
    plaintext_hash: &[u8; 32],
    before: FileFingerprint,
) -> Result<([u8; 32], u64, TempTag)> {
    let sealer = ContentSealer::new(key, total_len)?;
    let plaintext_hash = *plaintext_hash;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<std::io::Result<bytes::Bytes>>(2);
    let producer = tokio::spawn(async move {
        encrypt_file(source, sealer, total_len, plaintext_hash, before, tx).await
    });
    let stream = futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx));
    let stored = state
        .blobs
        .blobs()
        .add_stream(stream)
        .await
        .temp_tag()
        .await
        .context("store encrypted content");
    let produced = producer.await.context("content encrypt task panicked")?;
    let tag = stored?;
    let hash: [u8; 32] = *tag.hash().as_bytes();
    let (digest, blob_len) = match produced {
        Ok(finished) => finished,
        Err(err) => {
            discard_content_blob(state, space_id, hash).await;
            return Err(err);
        }
    };
    if digest != hash {
        discard_content_blob(state, space_id, hash).await;
        bail!("stored content hash differs from the sealed content digest");
    }
    state
        .blob_share_index
        .register(Hash::from(hash), space_id)
        .await;
    Ok((hash, blob_len, tag))
}

/// Stages a complete content blob that ended up unreferenced for reclaim; the
/// sweep still keeps it while anything live references the hash.
async fn discard_content_blob(state: &Arc<AppState>, space_id: &str, hash: [u8; 32]) {
    if let Err(err) = SpaceV2Service::stage_release(&state.space_v2, state, space_id, &[hash]).await
    {
        tracing::warn!(
            space_id = %space_id,
            error = %err,
            "failed to stage a discarded content blob for reclaim"
        );
    }
}

/// Reads the plaintext in chunk-size pieces, seals each, and feeds the framed
/// ciphertext to the blob import stream; returns the ciphertext digest and size.
///
/// Any failure after the header went out sends an error item down the stream,
/// so the store discards the import instead of committing a truncated blob.
async fn encrypt_file(
    file: tokio::fs::File,
    sealer: ContentSealer,
    total_len: u64,
    expected_plaintext_hash: [u8; 32],
    before: FileFingerprint,
    tx: tokio::sync::mpsc::Sender<std::io::Result<bytes::Bytes>>,
) -> Result<([u8; 32], u64)> {
    match encrypt_file_inner(
        file,
        sealer,
        total_len,
        expected_plaintext_hash,
        before,
        &tx,
    )
    .await
    {
        Ok(finished) => Ok(finished),
        Err(err) => {
            let _ = tx
                .send(Err(std::io::Error::other(format!("{err:#}"))))
                .await;
            Err(err)
        }
    }
}

/// The sealing pass of [`encrypt_file`]; the wrapper owns the error item.
///
/// The final chunk is held back until the source is confirmed unchanged: the
/// same fingerprint, EOF at `total_len` and a plaintext hash equal to the
/// `expected_plaintext_hash` the content key was derived from.
async fn encrypt_file_inner(
    mut file: tokio::fs::File,
    sealer: ContentSealer,
    total_len: u64,
    expected_plaintext_hash: [u8; 32],
    before: FileFingerprint,
    tx: &tokio::sync::mpsc::Sender<std::io::Result<bytes::Bytes>>,
) -> Result<([u8; 32], u64)> {
    let mut sealer = Some(sealer);
    let mut seal_hasher = blake3::Hasher::new();
    let mut plaintext_hasher = blake3::Hasher::new();
    let mut blob_len = 0u64;
    let header = sealer.as_ref().expect("sealer").header();
    seal_hasher.update(&header);
    blob_len += header.len() as u64;
    if tx.send(Ok(bytes::Bytes::from(header))).await.is_err() {
        bail!("content import stream closed before the header");
    }
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut remaining = total_len;
    let mut final_frame: Option<Vec<u8>> = None;
    while remaining > 0 {
        let want = remaining.min(CHUNK_SIZE as u64) as usize;
        file.read_exact(&mut buf[..want])
            .await
            .with_context(|| "source file is shorter than its declared length")?;
        remaining -= want as u64;
        plaintext_hasher.update(&buf[..want]);
        let mut sealed = Vec::new();
        sealer
            .as_mut()
            .expect("sealer")
            .seal(&buf[..want], &mut sealed)?;
        if remaining == 0 {
            final_frame = Some(sealed);
            break;
        }
        if sealed.is_empty() {
            continue;
        }
        seal_hasher.update(&sealed);
        blob_len += sealed.len() as u64;
        if tx.send(Ok(bytes::Bytes::from(sealed))).await.is_err() {
            bail!("content import stream closed mid-file");
        }
    }
    let mut eof_probe = [0u8; 1];
    let stable = fingerprint(&file).await? == before
        && file.read(&mut eof_probe).await? == 0
        && *plaintext_hasher.finalize().as_bytes() == expected_plaintext_hash;
    if !stable {
        bail!("source file changed while it was sealed");
    }
    if let Some(sealed) = final_frame
        && !sealed.is_empty()
    {
        seal_hasher.update(&sealed);
        blob_len += sealed.len() as u64;
        if tx.send(Ok(bytes::Bytes::from(sealed))).await.is_err() {
            bail!("content import stream closed before the last chunk");
        }
    }
    let mut tail = Vec::new();
    sealer.take().expect("sealer").finish(&mut tail)?;
    if !tail.is_empty() {
        seal_hasher.update(&tail);
        blob_len += tail.len() as u64;
        if tx.send(Ok(bytes::Bytes::from(tail))).await.is_err() {
            bail!("content import stream closed before the last chunk");
        }
    }
    Ok((*seal_hasher.finalize().as_bytes(), blob_len))
}

/// The current epoch key from the key store, checked against the projection.
fn current_epoch_key(
    keys: &super::SpaceKeys,
    projected: &crate::domain::space_v2_reducer::V2State,
) -> Result<(SymKey, u64)> {
    let epoch = projected
        .latest_head()
        .map(|head| head.body().key_epoch)
        .ok_or_else(|| anyhow!("space has no signed head"))?;
    let key = keys
        .epoch_keys
        .get(&epoch)
        .copied()
        .ok_or_else(|| anyhow!("key store holds no key for head epoch {epoch}"))?;
    Ok((key, epoch))
}

/// Loads the current snapshot entries for an owner: from the runtime cache, or
/// by decrypting the newest head's pages from the blob store.
pub(crate) async fn ensure_owner_entries(
    state: &AppState,
    space_id: &str,
    projected: &crate::domain::space_v2_reducer::V2State,
    keys: &super::SpaceKeys,
) -> Result<BTreeMap<String, ManifestEntry>> {
    if let Some(space) = state.space_v2.space(space_id)
        && space.runtime.entries_loaded
    {
        return Ok(space.runtime.entries);
    }
    let Some(latest) = projected.latest_head() else {
        return Ok(BTreeMap::new());
    };
    let Some(index_bytes) = read_blob(state, &latest.body().root).await? else {
        bail!(
            "snapshot index {} is missing from the store; refusing to sign",
            hex::encode(latest.body().root)
        );
    };
    let index = decode_snapshot_index(&index_bytes)?;
    let epoch_key = keys
        .epoch_keys
        .get(&index.key_epoch)
        .copied()
        .ok_or_else(|| anyhow!("no epoch key for epoch {}", index.key_epoch))?;
    let mut entries = BTreeMap::new();
    for page_ref in index.pages.as_slice() {
        let Some(page_bytes) = read_blob(state, &page_ref.hash).await? else {
            bail!(
                "snapshot page {} is missing from the store; refusing to sign",
                hex::encode(page_ref.hash)
            );
        };
        let page = decode_page(&page_bytes)?;
        if page_hash(&page_bytes) != page_ref.hash {
            bail!("page hash mismatch");
        }
        let plaintext = decrypt_page(&epoch_key, &page)?;
        for entry in plaintext.entries.as_slice() {
            if let Some(path) = entry.path_str() {
                entries.insert(path.to_owned(), entry.clone());
            }
        }
    }
    Ok(entries)
}

/// Prunes the deny registers for a new head and applies the new entries: a
/// closed grant stays listed until its `prune_at`; an active grant un-denies
/// its node; the extras are appended. Keeps both registers inside the head
/// limit for the lifetime of revocation windows.
async fn next_deny_registers(
    store: &SqliteTicketStore,
    space_id: &str,
    projected: &crate::domain::space_v2_reducer::V2State,
    extra_denied_grants: &[[u8; 16]],
    extra_denied_nodes: &[[u8; 32]],
    now: u64,
) -> Result<(Vec<[u8; 16]>, Vec<[u8; 32]>)> {
    let Ok(space_key) = space_id.parse::<kinhive_protocol::SpaceId>() else {
        return Ok((projected.denied_grants(), projected.denied_nodes()));
    };
    let mut keep_grants: BTreeSet<[u8; 16]> = BTreeSet::new();
    let mut keep_nodes: BTreeSet<[u8; 32]> = BTreeSet::new();
    let mut active_nodes: BTreeSet<[u8; 32]> = BTreeSet::new();
    for stream_id in store.list_stream_ids("grant:").await? {
        let Some(grant_id) = stream_id.strip_prefix("grant:") else {
            continue;
        };
        let Some(record) = store.materialize_grant(grant_id).await? else {
            continue;
        };
        if record.state.share_id != space_id {
            continue;
        }
        let Some(key) = record.grant_key() else {
            continue;
        };
        let node_hash = record
            .state
            .node_id
            .parse::<iroh::EndpointId>()
            .ok()
            .map(|node| kinhive_protocol::deny_node_hash(&space_key, &node));
        if record.state.is_closed() {
            if record
                .state
                .closed_prune_at
                .is_some_and(|prune_at| prune_at > now)
            {
                keep_grants.insert(key);
                if let Some(hash) = node_hash {
                    keep_nodes.insert(hash);
                }
            }
        } else if let Some(hash) = node_hash {
            active_nodes.insert(hash);
        }
    }
    let mut denied_grants: Vec<[u8; 16]> = projected
        .denied_grants()
        .into_iter()
        .filter(|grant| keep_grants.contains(grant))
        .collect();
    for grant in extra_denied_grants {
        if !denied_grants.contains(grant) {
            denied_grants.push(*grant);
        }
    }
    let mut denied_nodes: Vec<[u8; 32]> = projected
        .denied_nodes()
        .into_iter()
        .filter(|hash| keep_nodes.contains(hash) && !active_nodes.contains(hash))
        .collect();
    for node in extra_denied_nodes {
        if !denied_nodes.contains(node) {
            denied_nodes.push(*node);
        }
    }
    Ok((denied_grants, denied_nodes))
}
