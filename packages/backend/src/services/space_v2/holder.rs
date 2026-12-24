//! The holder path: join, head polling, key refresh, page fetch, decryption and
//! planning. [`super::materialize`] applies the plan.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use iroh::EndpointId;
use iroh_blobs::Hash;
use iroh_blobs::api::proto::BlobStatus;
use kinhive_protocol::{
    HeadAcceptance, ManifestEntry, OwnedWindow, Right, SignedHead, VerifiedHead, decode_page,
    decode_snapshot_index, decrypt_page, page_hash, plaintext_hash, verify_head,
};

use crate::AppState;
use crate::domain::space_v2_reducer::V2Event;
use crate::fs::selection::SelectionMatcher;
use crate::reconciler::{
    IncomingManifestEntry, ReconcilerConfig, plan_reconciliation_from_cursor_with_config,
};
use crate::services::share_service::collect_sync_batch_ops;

use super::materialize::{self, Origin, mirror_root};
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
        // The selection is local policy at the mirror root, re-read every pass:
        // a changed file re-plans the held head.
        let selection = match mirror_root(state, space_id).await {
            Ok(root) => SelectionMatcher::load(&root).await,
            Err(_) => SelectionMatcher::empty(),
        };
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
                    && space.runtime.materialized_selection == selection.digest()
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
            slot.runtime.entries_loaded = true;
        });

        // The decrypted snapshot feeds the same reconciler and apply step a v1
        // mirror uses, so the selection, the name policy and the conflict
        // rules are one implementation.
        let root_path = mirror_root(state, space_id).await?;
        std::fs::create_dir_all(&root_path)?;
        let mut local_extras = materialize::local_files(state, space_id, &root_path).await?;
        // A path this node does not download is not blocked by a local file.
        local_extras.retain(|path| selection.selects_rel(path, false));
        let tracked = state
            .mirror_state
            .mirrored_entries_cursor(space_id, state.config.mirror_cursor_batch_size)?;
        let selection_digest = selection.digest();
        let plan = plan_reconciliation_from_cursor_with_config(
            space_id.to_owned(),
            tracked,
            service.v2_manifest_input(space_id).into_iter(),
            local_extras,
            selection,
            // Every version has its own content key, so a renamed file never
            // keeps its ciphertext hash and there is no pair to match.
            ReconcilerConfig::low_memory(),
        )?;
        for conflict in &plan.new_conflicts {
            outcome
                .failures
                .push(format!("{}: {}", conflict.relative_path, conflict.details));
        }
        state
            .mirror_state
            .apply_batch(
                space_id,
                collect_sync_batch_ops(Vec::new(), plan.new_conflicts),
            )
            .await?;
        let applied = materialize::apply_actions(
            state,
            space_id,
            &entries,
            owner,
            &root_path,
            plan.actions,
            Origin::Pass,
        )
        .await?;
        outcome.materialized = applied.done.into_iter().map(|done| done.path).collect();
        outcome.failures.extend(applied.failures);
        if outcome.failures.is_empty() {
            service.with_space(space_id, |slot| {
                slot.runtime.materialized_seq = Some((verified.term(), verified.seq()));
                slot.runtime.materialized_selection = selection_digest;
            });
        }
        Ok(outcome)
    }

    /// The held snapshot's entry at `path` and the Space's owner; the outer
    /// `None` means the Space is unknown. Copies one entry, not the Space.
    pub(super) fn held_entry(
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

    /// Whether the entries of a head are in memory: a restart clears them until
    /// the next pass.
    pub(super) fn holds_snapshot(&self, space_id: &str) -> bool {
        super::read_spaces(&self.spaces)
            .get(space_id)
            .is_some_and(|space| space.runtime.entries_loaded)
    }

    /// Stages content hashes of `space_id` into the pending-reclaim machinery.
    pub async fn stage_release(
        &self,
        state: &AppState,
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
pub(super) async fn fetch_blob(
    state: &AppState,
    provider: EndpointId,
    hash: &[u8; 32],
) -> Result<()> {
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
