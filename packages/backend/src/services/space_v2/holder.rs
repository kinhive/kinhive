//! The holder path: join, head polling, key refresh, page fetch, decryption,
//! materialisation and the release after a verified write.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use iroh::EndpointId;
use iroh_blobs::Hash;
use iroh_blobs::api::proto::BlobStatus;
use kinhive_protocol::{
    CHUNK_SIZE, ContentReader, EntryKind, HeadAcceptance, ManifestEntry, OwnedWindow, SignedHead,
    VerifiedHead, decode_page, decode_snapshot_index, decrypt_page, page_hash, plaintext_hash,
    verify_head,
};
use tokio::io::AsyncReadExt;

use crate::AppState;
use crate::domain::space_v2_reducer::V2Event;
use crate::reconciler::IncomingManifestEntry;

use super::{Freshness, HeadSample, JoinV2, PageSet, SpaceV2, SpaceV2Service};

/// The most sources one holder samples per sync (R8: T = 8).
pub const MAX_HEAD_SOURCES: usize = 8;

/// One holder sync pass's outcome.
#[derive(Debug, Clone, Default)]
pub struct SyncOutcome {
    pub accepted_seq: Option<u64>,
    pub accepted_term: Option<u64>,
    pub key_pending: bool,
    pub halted: bool,
    pub materialized: Vec<String>,
}

/// One materialisation outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterializeOutcome {
    pub path: String,
    pub plaintext_hash: [u8; 32],
    pub released: Vec<[u8; 32]>,
}

/// The holder-facing sync status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncStatus {
    pub sampled: Vec<HeadSample>,
    pub freshness: Freshness,
    pub held_term: Option<u64>,
    pub held_seq: Option<u64>,
    pub halted: bool,
}

impl SpaceV2Service {
    /// Registers a joined owned v2 Space on this node: the claim's cycle-0
    /// window, the owner's address and the optional mirror root.
    pub async fn register_holder(
        state: &Arc<AppState>,
        space_id: &str,
        owner_addr: iroh::EndpointAddr,
        window: &OwnedWindow,
        root_path: Option<String>,
    ) -> Result<()> {
        let owner_string = owner_addr.id.to_string();
        let service = &state.space_v2;
        let already_registered = service.with_space(space_id, |slot| {
            slot.runtime.join.is_some() || slot.state.engine.is_some()
        });
        if already_registered {
            bail!("space {space_id} is already registered on this node");
        }
        let grant_id = crate::store::window_store::grant_id_hex(&window.body().grant_id);
        service
            .emit(
                space_id,
                &[V2Event::Joined {
                    owner_addr: owner_addr.clone(),
                    grant_id: grant_id.clone(),
                    root_path: root_path.clone(),
                }],
            )
            .await?;
        service.with_space(space_id, |slot| {
            slot.state.name = space_id.to_owned();
            slot.runtime.join = Some(JoinV2 {
                owner_node: owner_string,
                owner_addr: Some(owner_addr.clone()),
                grant_id,
                root_path: root_path.clone(),
                peers: Vec::new(),
            });
            slot.runtime.freshness = Freshness::Unguaranteed;
        });
        if let Some(root) = &root_path {
            std::fs::create_dir_all(root)?;
            state
                .mirror_state
                .upsert_read_mirror_root(space_id, root)
                .await?;
        }
        Ok(())
    }

    /// Adds a known serving peer for the Space (the holder learns peers only
    /// from peers it already met for that Space).
    pub fn add_holder_peer(&self, space_id: &str, peer: EndpointId) {
        self.with_space(space_id, |slot| {
            if let Some(join) = slot.runtime.join.as_mut()
                && join.owner_addr.as_ref().map(|addr| addr.id) != Some(peer)
                && !join.peers.contains(&peer)
            {
                join.peers.push(peer);
            }
        });
    }

    /// The head sources a holder samples: the owner and known serving peers, up
    /// to [`MAX_HEAD_SOURCES`].
    fn head_sources(&self, space_id: &str) -> Vec<iroh::EndpointAddr> {
        let Some(space) = self.space(space_id) else {
            return Vec::new();
        };
        let Some(join) = &space.runtime.join else {
            return Vec::new();
        };
        let mut sources: Vec<iroh::EndpointAddr> = Vec::new();
        if let Some(owner) = &join.owner_addr {
            sources.push(owner.clone());
        }
        for peer in &join.peers {
            if !sources.iter().any(|addr| addr.id == *peer) {
                sources.push(iroh::EndpointAddr::from(*peer));
            }
        }
        sources.truncate(MAX_HEAD_SOURCES);
        sources
    }

    /// Offers one signed head to the holder's acceptance tracker for `space_id`.
    pub fn offer_head(&self, space_id: &str, head: &SignedHead) -> Result<HeadAcceptance> {
        let verified = verify_head(head)?;
        Ok(self.offer_verified_head(space_id, head, &verified))
    }

    /// Offers a verified head to the holder's tracker, storing it on acceptance.
    pub fn offer_verified_head(
        &self,
        space_id: &str,
        head: &SignedHead,
        verified: &VerifiedHead,
    ) -> HeadAcceptance {
        if verified.space().to_string() != space_id {
            return HeadAcceptance::ForeignSpace;
        }
        self.with_space(space_id, |slot: &mut SpaceV2| {
            let verdict = slot.runtime.tracker.evaluate(verified);
            if verdict == HeadAcceptance::Accepted {
                slot.runtime.held_head = Some(head.clone());
                slot.runtime.held_verified = Some(verified.clone());
            }
            verdict
        })
    }

    /// Runs one holder sync pass: poll heads, accept the highest, refresh the
    /// key epoch, fetch changed pages, decrypt and materialise.
    pub async fn sync_space(state: &Arc<AppState>, space_id: &str) -> Result<SyncOutcome> {
        let service = &state.space_v2;
        let Some(space) = service.space(space_id) else {
            bail!("space {space_id} is not registered on this node");
        };
        let Some(join) = space.runtime.join.clone() else {
            bail!("space {space_id} has no join state");
        };
        let window = match crate::services::window_service::newest_window(
            &state.ticket_store,
            &join.grant_id,
        )
        .await?
        {
            Some(window) => window,
            None => bail!("space {space_id} has no window stored for its grant"),
        };
        if space.runtime.tracker.is_halted() {
            return Ok(SyncOutcome {
                halted: true,
                ..SyncOutcome::default()
            });
        }

        let sources = service.head_sources(space_id);
        let mut samples = Vec::new();
        let mut verified_heads: Vec<(String, SignedHead, VerifiedHead)> = Vec::new();
        for source in &sources {
            match crate::protocol::space::request_head_remote(
                &state.endpoint,
                source.clone(),
                &window,
            )
            .await
            {
                Ok(Some(head)) => match verify_head(&head) {
                    Ok(verified) if verified.space().to_string() == space_id => {
                        samples.push(HeadSample {
                            node_id: source.id.to_string(),
                            term: Some(verified.term()),
                            seq: Some(verified.seq()),
                            ok: true,
                        });
                        verified_heads.push((source.id.to_string(), head, verified));
                    }
                    _ => samples.push(HeadSample {
                        node_id: source.id.to_string(),
                        term: None,
                        seq: None,
                        ok: false,
                    }),
                },
                _ => samples.push(HeadSample {
                    node_id: source.id.to_string(),
                    term: None,
                    seq: None,
                    ok: false,
                }),
            }
        }
        let ok_sources: BTreeSet<&str> = samples
            .iter()
            .filter(|sample| sample.ok)
            .map(|sample| sample.node_id.as_str())
            .collect();
        let freshness = if ok_sources.len() >= 2 {
            Freshness::Guaranteed
        } else {
            Freshness::Unguaranteed
        };
        service.with_space(space_id, |slot| {
            slot.runtime.samples = samples.clone();
            slot.runtime.freshness = freshness;
        });

        let mut outcome = SyncOutcome::default();
        let mut accepted: Option<(SignedHead, VerifiedHead)> = None;
        for (_node, head, verified) in verified_heads {
            let verdict = service.offer_verified_head(space_id, &head, &verified);
            match verdict {
                HeadAcceptance::Accepted => accepted = Some((head, verified)),
                HeadAcceptance::Equivocation | HeadAcceptance::Halted => {
                    outcome.halted = true;
                }
                _ => {}
            }
        }
        if outcome.halted {
            return Ok(outcome);
        }
        if let Some((head, _)) = &accepted {
            service
                .emit(space_id, &[V2Event::HeadAccepted { head: head.clone() }])
                .await?;
        }
        let (head, verified) = match accepted {
            Some(pair) => pair,
            None => {
                // A duplicate head whose epoch key is still missing (a failed
                // KeyRelease) retries the key refresh and processing.
                let Some(space) = service.space(space_id) else {
                    return Ok(outcome);
                };
                let Some(held) = space.runtime.held_verified.clone() else {
                    return Ok(outcome);
                };
                if space.runtime.epoch_keys.contains_key(&held.key_epoch()) {
                    return Ok(outcome);
                }
                let Some(head) = space.runtime.held_head.clone() else {
                    return Ok(outcome);
                };
                (head, held)
            }
        };
        outcome.accepted_seq = Some(verified.seq());
        outcome.accepted_term = Some(verified.term());

        // Key refresh: an accepted head whose key epoch exceeds the held key
        // sends KeyRelease; until it succeeds the previous snapshot stays and
        // the status reports key pending.
        let held_epoch = service
            .space(space_id)
            .map(|space| space.runtime.epoch_keys.keys().next_back().copied())
            .unwrap_or(None);
        if held_epoch.is_none_or(|epoch| verified.key_epoch() > epoch) {
            let owner = join
                .owner_addr
                .clone()
                .ok_or_else(|| anyhow!("space {space_id} has no owner address"))?;
            match crate::protocol::space::request_key_release_remote(
                &state.endpoint,
                owner,
                &window,
            )
            .await
            {
                Ok(response) if response.epoch == verified.key_epoch() => {
                    service.with_space(space_id, |slot| {
                        slot.runtime.epoch_keys.insert(response.epoch, response.key);
                    });
                }
                _ => {
                    outcome.key_pending = true;
                    return Ok(outcome);
                }
            }
        }
        let Some(epoch_key) = service
            .space(space_id)
            .and_then(|space| space.runtime.epoch_keys.get(&verified.key_epoch()).copied())
        else {
            outcome.key_pending = true;
            return Ok(outcome);
        };

        // Fetch the snapshot index (the head's root addresses it) and the
        // changed pages.
        let root = *verified.root();
        let index_bytes = match super::read_blob(state, &root).await? {
            Some(bytes) => bytes,
            None => {
                let owner = join
                    .owner_id()
                    .ok_or_else(|| anyhow!("space {space_id} has no owner address"))?;
                fetch_blob(state, owner, &root).await?;
                super::read_blob(state, &root)
                    .await?
                    .ok_or_else(|| anyhow!("snapshot index {root:02x?} unavailable"))?
            }
        };
        if plaintext_hash(&index_bytes) != root {
            bail!("snapshot index hash mismatch");
        }
        let index = decode_snapshot_index(&index_bytes)?;
        if index.key_epoch != verified.key_epoch() {
            bail!("snapshot index epoch differs from the head");
        }

        let mut entries: BTreeMap<String, ManifestEntry> = BTreeMap::new();
        let mut new_pages: BTreeMap<[u8; 32], (u16, u16)> = BTreeMap::new();
        let mut page_plaintexts: BTreeMap<[u8; 32], Vec<ManifestEntry>> = BTreeMap::new();
        let mut content_refs: BTreeSet<[u8; 32]> = BTreeSet::new();
        let cached = service
            .space(space_id)
            .map(|space| space.runtime.page_plaintexts)
            .unwrap_or_default();

        let owner = join
            .owner_id()
            .ok_or_else(|| anyhow!("space {space_id} has no owner address"))?;
        for page_ref in index.pages.as_slice() {
            let page_entries = if let Some(cached) = cached.get(&page_ref.hash) {
                cached.clone()
            } else {
                let page_bytes = match super::read_blob(state, &page_ref.hash).await? {
                    Some(bytes) => bytes,
                    None => {
                        fetch_blob(state, owner, &page_ref.hash).await?;
                        super::read_blob(state, &page_ref.hash)
                            .await?
                            .ok_or_else(|| anyhow!("page {:02x?} unavailable", page_ref.hash))?
                    }
                };
                if page_hash(&page_bytes) != page_ref.hash {
                    bail!("page hash mismatch");
                }
                let page = decode_page(&page_bytes)?;
                for hash in page.storage.hashes() {
                    content_refs.insert(*hash);
                }
                let plaintext = decrypt_page(&epoch_key, &page)?;
                plaintext.entries.as_slice().to_vec()
            };
            for entry in &page_entries {
                if let Some(path) = entry.path_str() {
                    entries.insert(path.to_owned(), entry.clone());
                }
            }
            new_pages.insert(page_ref.hash, (page_ref.bucket, page_ref.part));
            page_plaintexts.insert(page_ref.hash, page_entries);
        }

        let previous_entries = service
            .space(space_id)
            .map(|space| space.runtime.entries)
            .unwrap_or_default();
        // A path that left the manifest (its bucket page no longer lists it)
        // is removed from the destination.
        for path in previous_entries.keys() {
            if !entries.contains_key(path) {
                remove_destination(state, space_id, path).await;
            }
        }

        let head_seq = verified.body().seq;
        // The share index learns the Space's v2 hashes from the pages the node
        // holds: page hashes, the index root and every storage-section ref.
        let mut held_hashes: Vec<Hash> = Vec::new();
        held_hashes.push(Hash::from(root));
        for page_ref in index.pages.as_slice() {
            held_hashes.push(Hash::from(page_ref.hash));
        }
        for hash in &content_refs {
            held_hashes.push(Hash::from(*hash));
        }
        state
            .blob_share_index
            .register_batch(&held_hashes, space_id)
            .await;

        service.with_space(space_id, |slot| {
            slot.runtime.entries = entries.clone();
            slot.runtime.pages = new_pages;
            slot.runtime.page_plaintexts = page_plaintexts;
            slot.runtime.page_sets.clear();
            slot.runtime.page_sets.insert(
                head_seq,
                PageSet {
                    pages: index.pages.as_slice().to_vec(),
                    content_refs: content_refs.into_iter().collect(),
                    key_epoch: verified.key_epoch(),
                },
            );
            slot.runtime.held_head = Some(head.clone());
            slot.runtime.held_verified = Some(verified.clone());
        });

        // Materialise every present entry (and remove tombstoned paths).
        let paths: Vec<String> = entries
            .iter()
            .filter(|(_, entry)| matches!(entry.kind, EntryKind::File { .. }))
            .map(|(path, _)| path.clone())
            .collect();
        for path in &paths {
            if let Some(done) = SpaceV2Service::materialize_entry(state, space_id, path).await? {
                outcome.materialized.push(done.path);
            }
        }
        for (path, entry) in &entries {
            if entry.is_tombstone() {
                remove_destination(state, space_id, path).await;
            }
        }
        Ok(outcome)
    }

    /// Materialises one manifest path to the holder's mirror root, verifying
    /// the plaintext, and — with serving off — stages the store copy for
    /// release once the destination write is verified.
    pub async fn materialize_entry(
        state: &Arc<AppState>,
        space_id: &str,
        path: &str,
    ) -> Result<Option<MaterializeOutcome>> {
        let service = &state.space_v2;
        let Some(space) = service.space(space_id) else {
            bail!("space {space_id} not registered");
        };
        let Some(entry) = space.runtime.entries.get(path).cloned() else {
            return Ok(None);
        };
        let EntryKind::File {
            size,
            content_key: key,
            ciphertexts,
            ..
        } = &entry.kind
        else {
            return Ok(None);
        };
        let mut hashes = Vec::new();
        let root = mirror_root(state, space_id).await?;
        let mut destination = DestinationFile::create(&root, path)?;
        let mut plaintext_hasher = blake3::Hasher::new();
        let mut written = 0u64;
        let mut buffer = vec![0u8; CHUNK_SIZE];
        for reference in ciphertexts.as_slice() {
            hashes.push(reference.hash);
            let blob = Hash::from(reference.hash);
            let status = state
                .blobs
                .blobs()
                .status(blob)
                .await
                .context("probe content blob")?;
            if !matches!(status, BlobStatus::Complete { size } if size == reference.size) {
                let owner = space
                    .runtime
                    .join
                    .as_ref()
                    .and_then(|join| join.owner_id())
                    .ok_or_else(|| anyhow!("space {space_id} has no owner address"))?;
                fetch_blob(state, owner, &reference.hash).await?;
                let status = state
                    .blobs
                    .blobs()
                    .status(blob)
                    .await
                    .context("probe content blob")?;
                if !matches!(status, BlobStatus::Complete { size } if size == reference.size) {
                    bail!(
                        "ciphertext {:02x?} is not complete in the store after fetch",
                        reference.hash
                    );
                }
            }
            let mut reader = state.blobs.blobs().reader(blob);
            let mut content = ContentReader::new(key);
            let mut ciphertext_hasher = blake3::Hasher::new();
            let mut clear = Vec::new();
            loop {
                let read = reader
                    .read(&mut buffer)
                    .await
                    .context("read content blob")?;
                if read == 0 {
                    break;
                }
                ciphertext_hasher.update(&buffer[..read]);
                clear.clear();
                content.push(&buffer[..read], &mut clear)?;
                plaintext_hasher.update(&clear);
                written += clear.len() as u64;
                destination.write(&clear)?;
            }
            content.finish()?;
            if *ciphertext_hasher.finalize().as_bytes() != reference.hash {
                bail!("ciphertext hash mismatch");
            }
        }
        if written != *size {
            bail!("decrypted size differs from the manifest entry");
        }
        destination.commit()?;
        let plaintext_digest = *plaintext_hasher.finalize().as_bytes();
        service.with_space(space_id, |slot| {
            slot.runtime
                .materialized
                .insert(path.to_owned(), plaintext_digest);
        });

        // Serving off: the store copy is released once the destination write is
        // verified. Serving on: the store copy stays and is served.
        let serving = service.serving(space_id);
        let mut released = Vec::new();
        if !serving && !hashes.is_empty() {
            service.stage_release(state, space_id, &hashes).await?;
            released = hashes;
        }
        Ok(Some(MaterializeOutcome {
            path: path.to_owned(),
            plaintext_hash: plaintext_digest,
            released,
        }))
    }

    /// Stages content hashes of `space_id` into the pending-reclaim machinery.
    pub async fn stage_release(
        &self,
        state: &Arc<AppState>,
        space_id: &str,
        hashes: &[[u8; 32]],
    ) -> Result<()> {
        let hexes: Vec<String> = hashes.iter().map(hex::encode).collect();
        state
            .mirror_state
            .stage_blob_reclaim(space_id, &hexes)
            .await?;
        Ok(())
    }

    /// The sync status of a joined Space: sampled node ids and their
    /// `(term, seq)`, and whether freshness is guaranteed.
    pub fn sync_status(&self, space_id: &str) -> Option<SyncStatus> {
        let space = self.space(space_id)?;
        Some(SyncStatus {
            sampled: space.runtime.samples.clone(),
            freshness: space.runtime.freshness,
            held_term: space.runtime.held_verified.as_ref().map(VerifiedHead::term),
            held_seq: space.runtime.held_verified.as_ref().map(VerifiedHead::seq),
            halted: space.runtime.tracker.is_halted(),
        })
    }

    /// The decrypted snapshot as the reconciler's input stream.
    ///
    /// Present files become `IncomingManifestEntry` with the ciphertext hash as
    /// the content hash and the `seq` of the head that last changed the entry
    /// as the v2 revision marker; tombstones are absent (deletes are implicit
    /// by absence from the manifest).
    pub fn v2_manifest_input(&self, space_id: &str) -> Vec<IncomingManifestEntry> {
        let Some(space) = self.space(space_id) else {
            return Vec::new();
        };
        space
            .runtime
            .entries
            .values()
            .filter(|entry| !entry.is_tombstone())
            .filter_map(|entry| {
                let path = entry.path_str()?.to_owned();
                let content_hash = entry
                    .live_refs()
                    .first()
                    .map(|reference| hex::encode(reference.hash))
                    .unwrap_or_default();
                Some(IncomingManifestEntry {
                    relative_path: path,
                    content_hash,
                    last_seen_revision: entry.version_seq.to_string(),
                })
            })
            .collect()
    }
}

/// Fetches `hash` into the local store from `provider` over the byte plane.
async fn fetch_blob(state: &Arc<AppState>, provider: EndpointId, hash: &[u8; 32]) -> Result<()> {
    state
        .content_fetcher
        .fetch_from(
            &state.blobs,
            &state.download_stats,
            provider,
            Hash::from(*hash),
        )
        .await
        .map_err(|failure| anyhow!("fetch {:02x?} failed: {failure:?}", hash))
}

/// The holder's mirror root for `space_id`.
async fn mirror_root(state: &Arc<AppState>, space_id: &str) -> Result<PathBuf> {
    if let Some(root) = state.space_v2.space(space_id).and_then(|space| {
        space
            .runtime
            .join
            .as_ref()
            .and_then(|join| join.root_path.clone())
    }) {
        return Ok(PathBuf::from(root));
    }
    let root = state
        .mirror_state
        .get_read_mirror_root(space_id)
        .await?
        .ok_or_else(|| anyhow!("space {space_id} has no mirror root"))?;
    Ok(PathBuf::from(root))
}

/// Destination write through a fresh temp file beside the target: bytes go out
/// as they decrypt, the temp is fsynced and renamed over the target on commit,
/// and dropped (removed) on any earlier exit. The temp name uses the watcher's
/// local-only prefix, so a half-written file is never picked up.
struct DestinationFile {
    tmp: PathBuf,
    target: PathBuf,
    file: Option<std::fs::File>,
}

impl DestinationFile {
    fn create(root: &Path, relative: &str) -> Result<Self> {
        let target = safe_join(root, relative)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let name = String::from_utf8(crate::sync::safe_root::next_temp_name())
            .context("temp file name is not utf-8")?;
        let tmp = target.with_file_name(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW);
        }
        let file = options.open(&tmp)?;
        Ok(Self {
            tmp,
            target,
            file: Some(file),
        })
    }

    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.file
            .as_mut()
            .context("destination file is closed")?
            .write_all(bytes)?;
        Ok(())
    }

    fn commit(mut self) -> Result<()> {
        let file = self.file.take().context("destination file is closed")?;
        file.sync_all()?;
        drop(file);
        if let Ok(metadata) = std::fs::symlink_metadata(&self.target)
            && metadata.file_type().is_symlink()
        {
            bail!("destination path is a symlink");
        }
        std::fs::rename(&self.tmp, &self.target)?;
        Ok(())
    }
}

impl Drop for DestinationFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.tmp);
    }
}

async fn remove_destination(state: &Arc<AppState>, space_id: &str, relative: &str) {
    let Ok(root) = mirror_root(state, space_id).await else {
        return;
    };
    if let Ok(target) = safe_join(&root, relative) {
        let _ = std::fs::remove_file(target);
    }
}

/// Joins a relative path under `root`, refusing absolute paths and `..`.
fn safe_join(root: &Path, relative: &str) -> Result<PathBuf> {
    if relative.is_empty() {
        bail!("empty relative path");
    }
    let mut target = root.to_path_buf();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => target.push(part),
            _ => bail!("path is not a canonical relative path"),
        }
    }
    Ok(target)
}

/// Starts the holder sync loop: every mirror-loop tick each joined owned v2
/// Space polls heads and materialises changes.
pub fn start_holder_sync_loop(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let tick = state.config.sync_loop_interval;
        loop {
            tokio::time::sleep(tick).await;
            let joined: Vec<String> = state
                .space_v2
                .spaces_snapshot()
                .into_iter()
                .filter(|(_, space)| {
                    space.runtime.join.is_some() && !space.runtime.tracker.is_halted()
                })
                .map(|(id, _)| id)
                .collect();
            for space_id in joined {
                if let Err(error) = SpaceV2Service::sync_space(&state, &space_id).await {
                    tracing::debug!(%error, space_id, "v2 holder sync failed");
                }
            }
        }
    })
}

/// Joins an owned v2 Space from an invite: claims the entitlement over its
/// ALPN, keeps the delivered cycle-0 window, registers the holder state and
/// records the joined Space. No `iroh-docs` document is created.
pub async fn join_v2_space(
    state: &Arc<AppState>,
    invite: &crate::domain::space_invite::SpaceInvite,
    nodes: &[iroh::EndpointAddr],
    root_path: Option<String>,
) -> Result<crate::api_types::Share, crate::error::AppError> {
    use crate::error::AppError;
    let space_key: kinhive_protocol::SpaceId = invite
        .space_id
        .parse()
        .map_err(|_| AppError::bad_request("invalid space id in invite"))?;
    if state.space_v2.knows(&invite.space_id) {
        return Err(AppError::conflict(
            "space is already owned or joined on this node",
        ));
    }
    if state
        .ticket_store
        .removed_share_ids()
        .await
        .map_err(|error| AppError::internal(format!("removal projection failed: {error}")))?
        .contains(&invite.space_id)
    {
        return Err(AppError::conflict(
            "share was removed on this peer and cannot be joined again",
        ));
    }
    let owner_addr = nodes
        .first()
        .cloned()
        .ok_or_else(|| AppError::bad_request("invite contains no source nodes"))?;
    let owner = owner_addr.id;
    if owner == state.endpoint.id() {
        return Err(AppError::bad_request(
            "cannot join your own share (self-join)",
        ));
    }
    let ticket = super::v2_ticket_string(&invite.space_id);
    let response = crate::protocol::entitlement_claim::claim_entitlement_remote(
        &state.endpoint,
        owner_addr.clone(),
        &ticket,
        &invite.entitlement_id,
    )
    .await
    .map_err(|error| AppError::internal(format!("entitlement claim failed: {error}")))?;
    if !response.ok {
        return Err(AppError::bad_request(
            response
                .error
                .unwrap_or_else(|| "entitlement claim refused".into()),
        ));
    }
    let Some(window_encoded) = response.window.as_deref() else {
        return Err(AppError::internal("claim returned no cycle-0 window"));
    };
    let window = crate::protocol::entitlement_claim::decode_window(window_encoded)
        .ok_or_else(|| AppError::internal("claim window did not decode"))?;
    if window.body().anchor != space_key {
        return Err(AppError::bad_request(
            "claim window was issued for another space",
        ));
    }
    let now = crate::services::window_service::now_secs();
    if let Err(error) = kinhive_protocol::verify_window(
        &window,
        &state.endpoint.id(),
        now,
        state.config.space_skew_secs,
        &kinhive_protocol::AllowAll,
    ) {
        return Err(AppError::bad_request(format!(
            "claim window did not verify: {error:?}"
        )));
    }
    crate::services::window_service::store_holder_window(&state.ticket_store, &window)
        .await
        .map_err(|error| {
            AppError::internal(format!("failed to store the claimed window: {error}"))
        })?;
    SpaceV2Service::register_holder(
        state,
        &invite.space_id,
        owner_addr.clone(),
        &window,
        root_path.clone(),
    )
    .await
    .map_err(|error| AppError::internal(format!("failed to register the v2 space: {error}")))?;
    let joined_id = crate::ticket_store::next_ticket_id(state);
    let record = crate::store::ticket_store::StoredJoinedTicket {
        id: joined_id.clone(),
        share_id: invite.space_id.clone(),
        ticket,
        joined_at: chrono::Utc::now().to_rfc3339(),
        root_path: root_path.clone(),
        issued_ticket_id: None,
    };
    state
        .ticket_store
        .insert_joined(&record)
        .await
        .map_err(|error| AppError::internal(format!("failed to persist joined ticket: {error}")))?;
    state
        .record_activity(
            crate::activity::ActivityEventKind::ShareJoined,
            format!("Joined share {}", invite.space_id),
            Some(invite.space_id.clone()),
            None,
            Some(joined_id),
        )
        .await;
    Ok(crate::api_types::Share {
        id: invite.space_id.clone(),
        name: None,
        created_at: None,
        root_path,
        capability: crate::handlers::peer_api::ShareCapability::Read,
        auto_granted_peers: None,
    })
}
