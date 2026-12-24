//! The holder path: join, head polling, key refresh, page fetch, decryption,
//! materialisation and the release after a verified write.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use crate::mirror_state::{ConflictKind, PathKind};
use crate::sync::safe_root::{ChunkSource, ContainmentError, LocalRelPath, SafeRoot, WriteMode};

use anyhow::{Context, Result, anyhow, bail};
use iroh::EndpointId;
use iroh_blobs::Hash;
use iroh_blobs::api::proto::BlobStatus;
use kinhive_protocol::{
    CHUNK_SIZE, ContentReader, EntryKind, HeadAcceptance, ManifestEntry, OwnedWindow, Right,
    SignedHead, SymKey, VerifiedHead, decode_page, decode_snapshot_index, decrypt_page, page_hash,
    plaintext_hash, verify_head,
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
    /// Per-path failures of this pass; the head only counts as materialised
    /// when this is empty.
    pub failures: Vec<String>,
}

/// The control-plane deadline for one request: the connect allowance plus the
/// read deadline.
fn control_deadline(state: &AppState) -> std::time::Duration {
    state
        .config
        .provider_connect_timeout
        .saturating_add(std::time::Duration::from_secs(
            state.config.space_read_deadline_secs,
        ))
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
            let head_result = tokio::time::timeout(
                control_deadline(state),
                crate::protocol::space::request_head_remote(
                    &state.endpoint,
                    source.clone(),
                    &window,
                ),
            )
            .await
            .unwrap_or_else(|_| Err(anyhow!("Head request timed out")));
            match head_result {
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
                if space.runtime.epoch_keys.contains_key(&held.key_epoch())
                    && space.runtime.materialized_seq == Some((held.term(), held.seq()))
                {
                    return Ok(outcome);
                }
                if space.runtime.fetch_only
                    && space.runtime.materialized_seq == Some((held.term(), held.seq()))
                {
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
        if window.body().rights.contains(Right::Read)
            && held_epoch.is_none_or(|epoch| verified.key_epoch() > epoch)
        {
            let owner = join
                .owner_addr
                .clone()
                .ok_or_else(|| anyhow!("space {space_id} has no owner address"))?;
            let key_result = tokio::time::timeout(
                control_deadline(state),
                crate::protocol::space::request_key_release_remote(&state.endpoint, owner, &window),
            )
            .await
            .unwrap_or_else(|_| Err(anyhow!("KeyRelease timed out")));
            match key_result {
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

        if !window.body().rights.contains(Right::Read) {
            // A Fetch-only holder mirrors the ciphertext the storage sections
            // name: nothing is decrypted and nothing is materialised.
            let owner = join
                .owner_id()
                .ok_or_else(|| anyhow!("space {space_id} has no owner address"))?;
            let mut content_refs: BTreeSet<[u8; 32]> = BTreeSet::new();
            let mut new_pages: BTreeMap<[u8; 32], (u16, u16)> = BTreeMap::new();
            let mut held_hashes: Vec<Hash> = vec![Hash::from(root)];
            for page_ref in index.pages.as_slice() {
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
                    let blob = Hash::from(*hash);
                    if !matches!(
                        state
                            .blobs
                            .blobs()
                            .status(blob)
                            .await
                            .context("probe content blob")?,
                        BlobStatus::Complete { .. }
                    ) {
                        fetch_blob(state, owner, hash).await?;
                    }
                    held_hashes.push(blob);
                }
                held_hashes.push(Hash::from(page_ref.hash));
                new_pages.insert(page_ref.hash, (page_ref.bucket, page_ref.part));
            }
            state
                .blob_share_index
                .register_batch(&held_hashes, space_id)
                .await;
            let head_seq = verified.body().seq;
            service.with_space(space_id, |slot| {
                slot.runtime.fetch_only = true;
                slot.runtime.entries.clear();
                slot.runtime.pages = new_pages;
                slot.runtime.page_sets.clear();
                slot.runtime.page_sets.insert(
                    head_seq,
                    PageSet {
                        pages: index.pages.as_slice().to_vec(),
                        content_refs: content_refs.into_iter().collect(),
                        key_epoch: verified.key_epoch(),
                    },
                );
                slot.runtime.materialized_seq = Some((verified.term(), verified.seq()));
            });
            return Ok(outcome);
        }
        let Some(epoch_key) = service
            .space(space_id)
            .and_then(|space| space.runtime.epoch_keys.get(&verified.key_epoch()).copied())
        else {
            outcome.key_pending = true;
            return Ok(outcome);
        };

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
            slot.runtime.fetch_only = false;
        });

        // Reconcile the decrypted manifest with what this node materialised:
        // deletes first (deepest first, pruning emptied directories), then
        // only the writes whose manifest row or file differs.
        let root_path = mirror_root(state, space_id).await?;
        std::fs::create_dir_all(&root_path)?;
        let safe_root = SafeRoot::new(&root_path)?;
        let tracked = state
            .mirror_state
            .list_mirrored_entries_sorted(space_id)
            .await?;
        let desired: BTreeMap<String, (String, String)> = entries
            .iter()
            .filter(|(_, entry)| matches!(entry.kind, EntryKind::File { .. }))
            .map(|(path, entry)| {
                let hash = entry
                    .live_refs()
                    .first()
                    .map(|reference| hex::encode(reference.hash))
                    .unwrap_or_default();
                (path.clone(), (hash, entry.version_seq.to_string()))
            })
            .collect();
        let mut failures: Vec<String> = Vec::new();
        let mut removals: Vec<String> = tracked
            .iter()
            .filter(|row| row.path_kind == PathKind::Mirrored)
            .map(|row| row.relative_path.clone())
            .filter(|path| !desired.contains_key(path))
            .collect();
        removals.sort_by(|a, b| {
            let depth = |path: &str| path.matches('/').count();
            depth(b).cmp(&depth(a)).then_with(|| b.cmp(a))
        });
        for path in removals {
            let Some(rel) = local_rel_path(&path) else {
                failures.push(format!("{path}: path is not a valid relative path"));
                continue;
            };
            // The row is what makes the file this mirror's own: it goes only
            // once the file is gone, so a refused removal is retried and the
            // leftover never turns into a local-only file.
            if let Err(err) = safe_root.remove_file(&rel)
                && !mirrored_file_is_gone(&err)
            {
                failures.push(format!("{path}: remove: {err}"));
                if let Err(err) = state
                    .mirror_state
                    .record_conflict(
                        space_id,
                        &path,
                        ConflictKind::FileSystemApplyError,
                        &format!("failed to remove the file: {err}"),
                    )
                    .await
                {
                    failures.push(format!("{path}: {err}"));
                }
                continue;
            }
            prune_empty_parents(&safe_root, &rel);
            let settled = async {
                state
                    .mirror_state
                    .clear_conflict(space_id, &path, ConflictKind::FileSystemApplyError)
                    .await?;
                state.mirror_state.delete_entry(space_id, &path).await
            };
            if let Err(err) = settled.await {
                failures.push(format!("{path}: {err}"));
            }
        }
        let mirrored: std::collections::HashMap<&str, _> = tracked
            .iter()
            .filter(|row| row.path_kind == PathKind::Mirrored)
            .map(|row| (row.relative_path.as_str(), row))
            .collect();
        for (path, (hash, revision)) in &desired {
            let up_to_date = mirrored.get(path.as_str()).is_some_and(|row| {
                row.content_hash.as_deref() == Some(hash.as_str())
                    && row.last_seen_revision.as_deref() == Some(revision.as_str())
            }) && root_path.join(path).exists();
            if up_to_date {
                continue;
            }
            let Some(entry) = entries.get(path) else {
                continue;
            };
            match materialize_file(state, space_id, path, entry, owner, &root_path).await {
                Ok(Some(done)) => outcome.materialized.push(done.path),
                Ok(None) => {}
                Err(err) => failures.push(format!("{path}: {err}")),
            }
        }
        if !failures.is_empty() {
            outcome.failures = failures;
            return Ok(outcome);
        }
        service.with_space(space_id, |slot| {
            slot.runtime.materialized_seq = Some((verified.term(), verified.seq()));
        });
        Ok(outcome)
    }

    /// Materialises one path of the held snapshot to the holder's mirror root.
    pub async fn materialize_entry(
        state: &Arc<AppState>,
        space_id: &str,
        path: &str,
    ) -> Result<Option<MaterializeOutcome>> {
        let Some((entry, owner)) = state.space_v2.held_entry(space_id, path) else {
            bail!("space {space_id} not registered");
        };
        let Some(entry) = entry else {
            return Ok(None);
        };
        let owner = owner.ok_or_else(|| anyhow!("space {space_id} has no owner address"))?;
        let root = mirror_root(state, space_id).await?;
        materialize_file(state, space_id, path, &entry, owner, &root).await
    }

    /// The held snapshot's entry at `path` and the Space's owner; the outer
    /// `None` means the Space is unknown. Copies one entry, not the Space.
    fn held_entry(
        &self,
        space_id: &str,
        path: &str,
    ) -> Option<(Option<ManifestEntry>, Option<EndpointId>)> {
        let spaces = super::read_spaces(&self.spaces);
        let runtime = &spaces.get(space_id)?.runtime;
        Some((
            runtime.entries.get(path).cloned(),
            runtime.join.as_ref().and_then(JoinV2::owner_id),
        ))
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

/// Writes one snapshot entry to the mirror root, verifying the plaintext, and
/// — with serving off — stages the store copy for release once the destination
/// write is verified.
///
/// The write goes through [`SafeRoot`]: directories are opened without
/// following symlinks and the content is streamed decrypted, so memory stays
/// bounded by one content chunk. A path the mirror does not own yet is a
/// local-only file: it is never overwritten and the collision is recorded as a
/// conflict (SPACE-001).
async fn materialize_file(
    state: &Arc<AppState>,
    space_id: &str,
    path: &str,
    entry: &ManifestEntry,
    owner: EndpointId,
    root: &std::path::Path,
) -> Result<Option<MaterializeOutcome>> {
    let service = &state.space_v2;
    let EntryKind::File {
        size,
        content_key: key,
        ciphertexts,
        ..
    } = &entry.kind
    else {
        return Ok(None);
    };
    std::fs::create_dir_all(root)?;
    let Some(rel) = local_rel_path(path) else {
        bail!("{path} is not a canonical relative path");
    };
    let tracked = state.mirror_state.get_entry(space_id, path).await?;
    if tracked.is_none() && root.join(path).symlink_metadata().is_ok() {
        state
            .mirror_state
            .record_conflict(
                space_id,
                path,
                ConflictKind::IncomingSharedPathBlocked,
                "incoming manifest path collides with a local-only file",
            )
            .await?;
        bail!("{path} collides with a local-only file");
    }
    let mut hashes = Vec::new();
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
    }
    let parts: Vec<(Hash, u64)> = ciphertexts
        .as_slice()
        .iter()
        .map(|reference| (Hash::from(reference.hash), reference.size))
        .collect();
    let mut source = DecryptedContentSource::new(state.blobs.clone(), parts, *key, *size)?;
    let write_root = root.to_owned();
    let write_rel = rel.clone();
    let write_path = path.to_owned();
    let plaintext_digest = tokio::task::spawn_blocking(move || -> Result<[u8; 32]> {
        let safe_root = SafeRoot::new(&write_root)?;
        safe_root
            .write_atomic_from_chunks(&write_rel, &mut source, WriteMode::Replace)
            .map_err(|err| anyhow!("write {write_path}: {err}"))?;
        source
            .plaintext_digest()
            .ok_or_else(|| anyhow!("{write_path}: plaintext hash was not computed"))
    })
    .await
    .context("materialise task panicked")??;
    let content_hash = ciphertexts
        .as_slice()
        .first()
        .map(|reference| hex::encode(reference.hash))
        .unwrap_or_default();
    state
        .mirror_state
        .upsert_entry(
            space_id,
            path,
            PathKind::Mirrored,
            Some(&content_hash),
            Some(&entry.version_seq.to_string()),
        )
        .await?;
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

/// Whether a refused removal means the mirrored file is already not there: it
/// is missing, or the user put a symlink or a directory in its place.
fn mirrored_file_is_gone(err: &ContainmentError) -> bool {
    match err {
        ContainmentError::SymlinkRefused(_) | ContainmentError::NotADirectory(_) => true,
        ContainmentError::Io(err) => matches!(
            err.kind(),
            std::io::ErrorKind::NotFound
                | std::io::ErrorKind::NotADirectory
                | std::io::ErrorKind::IsADirectory
        ),
        _ => false,
    }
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

/// Parses a manifest path into a contained relative path: forward-slash
/// segments only; empty segments and non-normal components are refused.
fn local_rel_path(path: &str) -> Option<LocalRelPath> {
    let segments: Vec<Vec<u8>> = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| part.as_bytes().to_vec())
        .collect();
    if segments.is_empty() {
        return None;
    }
    LocalRelPath::parse(segments).ok()
}

/// Removes the emptied parent directories of a removed file, deepest first,
/// stopping at the mirror root or at the first directory that is not empty.
fn prune_empty_parents(safe_root: &SafeRoot, rel: &LocalRelPath) {
    let mut current = rel.parent();
    while let Some(parent) = current {
        if parent.as_bytes().is_empty() {
            break;
        }
        if safe_root.remove_dir(&parent).is_err() {
            break;
        }
        current = parent.parent();
    }
}

/// Decrypted content of one file, read on demand from the blob store.
///
/// A producer task reads the ciphertext blobs chunk by chunk, decrypts through
/// [`ContentReader`] and hands the plaintext over a bounded channel, so the
/// writer's pace drives the read and one content chunk stays resident.
#[derive(Debug)]
struct DecryptedContentSource {
    store: iroh_blobs::api::Store,
    parts: Vec<(Hash, u64)>,
    key: SymKey,
    expected_len: u64,
    handle: tokio::runtime::Handle,
    open: Option<tokio::sync::mpsc::Receiver<std::io::Result<bytes::Bytes>>>,
    hasher: blake3::Hasher,
    plaintext_digest: Option<[u8; 32]>,
}

impl DecryptedContentSource {
    fn new(
        store: iroh_blobs::api::Store,
        parts: Vec<(Hash, u64)>,
        key: SymKey,
        expected_len: u64,
    ) -> Result<Self> {
        let handle = tokio::runtime::Handle::try_current()
            .map_err(|_| anyhow!("a content source requires a tokio runtime"))?;
        Ok(Self {
            store,
            parts,
            key,
            expected_len,
            handle,
            open: None,
            hasher: blake3::Hasher::new(),
            plaintext_digest: None,
        })
    }

    fn plaintext_digest(&self) -> Option<[u8; 32]> {
        self.plaintext_digest
    }

    fn open(&mut self) {
        self.hasher = blake3::Hasher::new();
        self.plaintext_digest = None;
        self.open = Some(spawn_decrypted_reader(
            self.handle.clone(),
            self.store.clone(),
            self.parts.clone(),
            self.key,
        ));
    }
}

impl ChunkSource for DecryptedContentSource {
    fn expected_len(&self) -> u64 {
        self.expected_len
    }

    fn next_chunk(&mut self) -> Option<std::io::Result<bytes::Bytes>> {
        if self.open.is_none() {
            self.open();
        }
        match self.open.as_mut()?.blocking_recv() {
            Some(Ok(bytes)) => {
                self.hasher.update(&bytes);
                Some(Ok(bytes))
            }
            Some(Err(err)) => Some(Err(err)),
            None => {
                self.plaintext_digest = Some(*self.hasher.finalize().as_bytes());
                None
            }
        }
    }

    fn rewind(&mut self) -> std::io::Result<()> {
        self.open();
        Ok(())
    }
}

/// Reads the ciphertext blobs on the runtime, decrypts them through
/// [`ContentReader`] and feeds the plaintext chunks into the source's channel.
fn spawn_decrypted_reader(
    handle: tokio::runtime::Handle,
    store: iroh_blobs::api::Store,
    parts: Vec<(Hash, u64)>,
    key: SymKey,
) -> tokio::sync::mpsc::Receiver<std::io::Result<bytes::Bytes>> {
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    handle.spawn(async move {
        let mut content = ContentReader::new(&key);
        let mut buffer = vec![0u8; CHUNK_SIZE];
        let mut clear = Vec::new();
        for (hash, _size) in parts {
            let mut reader = store.blobs().reader(hash);
            loop {
                let read = match reader.read(&mut buffer).await {
                    Ok(read) => read,
                    Err(err) => {
                        let _ = tx.send(Err(std::io::Error::other(err.to_string()))).await;
                        return;
                    }
                };
                if read == 0 {
                    break;
                }
                clear.clear();
                if let Err(err) = content.push(&buffer[..read], &mut clear) {
                    let _ = tx.send(Err(std::io::Error::other(err.to_string()))).await;
                    return;
                }
                if !clear.is_empty()
                    && tx
                        .send(Ok(bytes::Bytes::copy_from_slice(&clear)))
                        .await
                        .is_err()
                {
                    return;
                }
            }
        }
        if let Err(err) = content.finish() {
            let _ = tx.send(Err(std::io::Error::other(err.to_string()))).await;
        }
    });
    rx
}

/// Starts the holder sync loop: every mirror-loop tick each joined owned v2
/// Space polls heads and materialises changes.
pub fn start_holder_sync_loop(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let tick = state.config.sync_loop_interval;
        let in_flight: Arc<std::sync::Mutex<std::collections::HashSet<String>>> =
            Arc::new(std::sync::Mutex::new(std::collections::HashSet::new()));
        let mut tasks = tokio::task::JoinSet::new();
        loop {
            tokio::time::sleep(tick).await;
            while tasks.try_join_next().is_some() {}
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
                let started = {
                    let mut running = in_flight
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    running.insert(space_id.clone())
                };
                if !started {
                    continue;
                }
                let state = state.clone();
                let in_flight = in_flight.clone();
                tasks.spawn(async move {
                    if let Err(error) = SpaceV2Service::sync_space(&state, &space_id).await {
                        tracing::debug!(%error, space_id, "v2 holder sync failed");
                    }
                    let mut running = in_flight
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    running.remove(&space_id);
                });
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
