//! Applying a reconciliation plan of an owned v2 Space to the holder's mirror
//! root: ciphertext fetch, decryption, the shared apply step, and the release
//! of the store copy after a verified write.
//!
//! Spec: specs/sync-reconciliation.md § "Manifest Log"

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, anyhow, bail};
use iroh::EndpointId;
use iroh_blobs::Hash;
use iroh_blobs::api::proto::BlobStatus;
use kinhive_protocol::{
    CHUNK_SIZE, ContentReader, EntryKind, ManifestEntry, SymKey, plaintext_hash,
};
use tokio::io::AsyncReadExt;

use crate::AppState;
use crate::mirror_state::{ConflictKind, PathKind};
use crate::reconciler::ReconciliationAction;
use crate::services::share_service::{
    collect_sync_batch_ops, flush_apply_batch, record_compat_entries,
};
use crate::sync::apply::FsApplyResult;
use crate::sync::{
    ApplyOutcome, ChunkSource, CompatEntry, FsApplyContent, FsApplyResultKind, FsApplyWork,
    LocalNamePolicy, NameMapIndex, SafeRelativePath, SafeRoot, apply_batch_with_policy,
    resolve_wire_path,
};

use super::SpaceV2Service;
use super::holder::fetch_blob;

/// One materialisation outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterializeOutcome {
    pub path: String,
    pub size: u64,
    pub plaintext_hash: [u8; 32],
    /// Whether any ciphertext had to be fetched from the owner.
    pub fetched: bool,
    pub released: Vec<[u8; 32]>,
}

/// Why a path cannot be materialised on request right now, worded for the user.
#[derive(Debug)]
pub struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// Who asked for a write: a sync pass leaves freed paths alone, a request for
/// one path brings it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    Pass,
    Request,
}

/// What one plan did: the files written, and one line per path that failed.
#[derive(Debug, Default)]
pub(super) struct Applied {
    pub done: Vec<MaterializeOutcome>,
    pub failures: Vec<String>,
    /// How many of `failures` are paths a local file occupies.
    pub blocked: usize,
}

type PlaintextDigest = Arc<Mutex<Option<[u8; 32]>>>;

fn set_digest(slot: &PlaintextDigest, value: Option<[u8; 32]>) {
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = value;
}

/// A planned write whose ciphertext is complete in the store.
struct Staged {
    size: u64,
    hashes: Vec<[u8; 32]>,
    fetched: bool,
    digest: PlaintextDigest,
}

impl SpaceV2Service {
    /// Materialises one path of the held snapshot to the holder's mirror root,
    /// whatever its row says: a freed path comes back, a mirrored one is
    /// written again. `None` when the snapshot has no file at `path`; a
    /// [`Refused`] error when no snapshot is loaded or a local file is in the
    /// way.
    pub async fn materialize_entry(
        state: &AppState,
        space_id: &str,
        path: &str,
    ) -> Result<Option<MaterializeOutcome>> {
        let Some((entry, owner)) = state.space_v2.held_entry(space_id, path) else {
            bail!("space {space_id} not registered");
        };
        if entry.is_none() && !state.space_v2.holds_snapshot(space_id) {
            bail!(Refused(
                "this node has not loaded the Space's files since it started; try again after it \
                 has synced with the owner"
                    .to_owned()
            ));
        }
        let Some(entry) = entry.filter(|entry| !entry.is_tombstone()) else {
            return Ok(None);
        };
        let owner = owner.ok_or_else(|| anyhow!("space {space_id} has no owner address"))?;
        let root = mirror_root(state, space_id).await?;
        std::fs::create_dir_all(&root)?;
        let content_hash = content_hash(&entry);
        let last_seen_revision = entry.version_seq.to_string();
        // Only a mirrored row has a file of this mirror behind it. Anything
        // else at the path is a local-only file (SPACE-001).
        let action = match state.mirror_state.get_entry(space_id, path).await? {
            Some(row) if row.path_kind == PathKind::Mirrored => ReconciliationAction::Update {
                relative_path: path.to_owned(),
                old_content_hash: row.content_hash.unwrap_or_default(),
                new_content_hash: content_hash,
                last_seen_revision,
            },
            _ => ReconciliationAction::Create {
                relative_path: path.to_owned(),
                content_hash,
                last_seen_revision,
            },
        };
        let entries = BTreeMap::from([(path.to_owned(), entry)]);
        let mut applied = apply_actions(
            state,
            space_id,
            &entries,
            owner,
            &root,
            vec![action],
            Origin::Request,
        )
        .await?;
        if applied.blocked > 0 {
            bail!(Refused(applied.failures.join("; ")));
        }
        if !applied.failures.is_empty() {
            bail!("{}", applied.failures.join("; "));
        }
        Ok(applied.done.pop())
    }
}

/// The hash a mirror row carries for `entry`: its first ciphertext blob.
pub(super) fn content_hash(entry: &ManifestEntry) -> String {
    entry
        .live_refs()
        .first()
        .map(|reference| hex::encode(reference.hash))
        .unwrap_or_default()
}

/// Every file under `root` in wire form, read through the name map. A manifest
/// path without a mirror row that is in this set is blocked by a local-only
/// file (SPACE-001).
pub(super) async fn local_files(
    state: &AppState,
    space_id: &str,
    root: &Path,
) -> Result<HashSet<String>> {
    let index = NameMapIndex::from_rows(state.mirror_state.list_name_map(space_id).await?);
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || {
        walkdir::WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_file())
            .filter_map(|entry| {
                let relative = entry.path().strip_prefix(&root).ok()?;
                let local = crate::sync::wire_path::wire_path_string_from_local(relative)?;
                if local == crate::fs::selection::SELECT_FILE_NAME {
                    return None;
                }
                String::from_utf8(index.reverse_lookup(local.as_bytes())?).ok()
            })
            .collect()
    })
    .await
    .context("local scan panicked")
}

/// Applies `actions` to `root`: removals first (deepest first, pruning emptied
/// directories), so a file and a directory can trade places, then the writes.
///
/// A path that fails is reported and the rest go on. Files are written one at a
/// time, each under the Space's mirror lock, so freeing or restoring a path
/// waits for one write and never for the whole pass.
pub(super) async fn apply_actions(
    state: &AppState,
    space_id: &str,
    entries: &BTreeMap<String, ManifestEntry>,
    owner: EndpointId,
    root: &Path,
    actions: Vec<ReconciliationAction>,
    origin: Origin,
) -> Result<Applied> {
    let mut pass = Pass {
        state,
        space_id,
        root,
        policy: state
            .mirror_state
            .local_name_policy_for_root(space_id, root),
        known_names: state.mirror_state.list_name_map(space_id).await?,
        conflicts: HashMap::new(),
        applied: Applied::default(),
    };
    for conflict in state.mirror_state.list_active_conflicts(space_id).await? {
        pass.conflicts
            .entry(conflict.relative_path)
            .or_default()
            .push(conflict.kind);
    }
    let mut index = NameMapIndex::from_rows(pass.known_names.iter().cloned());

    let mut removals: Vec<String> = Vec::new();
    let mut metadata: Vec<ReconciliationAction> = Vec::new();
    let mut writes: Vec<ReconciliationAction> = Vec::new();
    for action in actions {
        match action {
            ReconciliationAction::Delete { relative_path } => removals.push(relative_path),
            ReconciliationAction::Create { .. } | ReconciliationAction::Update { .. } => {
                writes.push(action);
            }
            // Metadata only: no content to fetch and no file to touch.
            _ => metadata.push(action),
        }
    }

    removals.sort_by(|a, b| {
        let depth = |path: &str| path.matches('/').count();
        depth(b).cmp(&depth(a)).then_with(|| b.cmp(a))
    });
    if !removals.is_empty() {
        let _mirror = state.space_v2.lock_mirror(space_id).await;
        let blocking_root = root.to_owned();
        let policy = pass.policy;
        let (outcome, returned) = tokio::task::spawn_blocking(move || {
            let outcome = remove_files(&blocking_root, removals, &mut index, policy);
            (outcome, index)
        })
        .await
        .context("removal task panicked")?;
        index = returned;
        pass.settle(outcome, None).await?;
    }

    if !metadata.is_empty() {
        let _mirror = state.space_v2.lock_mirror(space_id).await;
        let mut batch = Vec::with_capacity(metadata.len());
        for action in metadata {
            // Restored since the plan was made: the row is a mirrored file's.
            if let ReconciliationAction::MarkFreed { relative_path, .. } = &action
                && pass.row_kind(relative_path).await? != Some(PathKind::Freed)
            {
                continue;
            }
            batch.push(FsApplyWork {
                action,
                content: FsApplyContent::None,
            });
        }
        let outcome = flush_apply_batch(root, batch, &mut index, pass.policy).await?;
        pass.settle(outcome, None).await?;
    }

    for action in writes {
        let (ReconciliationAction::Create { relative_path, .. }
        | ReconciliationAction::Update { relative_path, .. }) = &action
        else {
            continue;
        };
        let relative_path = relative_path.clone();
        let Some(entry) = entries.get(&relative_path) else {
            continue;
        };
        // Looked up before the content is fetched, decrypted and written: a
        // blocked path is planned again every pass.
        let mirrored = pass.row_kind(&relative_path).await? == Some(PathKind::Mirrored);
        let blocking_root = root.to_owned();
        let policy = pass.policy;
        let path = relative_path.clone();
        let (occupied, names, returned) = tokio::task::spawn_blocking(move || {
            let (occupied, names) =
                target_occupied(&blocking_root, &policy, &mut index, &path, !mirrored);
            (occupied, names, index)
        })
        .await
        .context("target lookup panicked")?;
        index = returned;
        if occupied {
            let message = format!("Local-only file blocks incoming shared path: {relative_path}");
            let outcome = ApplyOutcome {
                results: vec![FsApplyResult {
                    relative_path,
                    kind: FsApplyResultKind::LocalPathBlocked { message },
                }],
                compat_entries: names,
            };
            pass.settle(outcome, None).await?;
            continue;
        }
        let (content, stage) = match stage_content(state, entry, owner).await {
            Ok(staged) => staged,
            Err(err) => {
                pass.applied
                    .failures
                    .push(format!("{relative_path}: {err:#}"));
                continue;
            }
        };

        let _mirror = state.space_v2.lock_mirror(space_id).await;
        let row = state
            .mirror_state
            .get_entry(space_id, &relative_path)
            .await?;
        let kind = row.as_ref().map(|row| row.path_kind);
        if origin == Origin::Pass && kind == Some(PathKind::Freed) {
            // Freed since the plan was made.
            pass.release(&stage).await?;
            continue;
        }
        // Written since the plan was made (a restore): the file there is the
        // mirror's own, so it is replaced rather than taken for a local one.
        let action = match (action, &row) {
            (
                ReconciliationAction::Create {
                    relative_path,
                    content_hash,
                    last_seen_revision,
                },
                Some(row),
            ) if row.path_kind == PathKind::Mirrored => ReconciliationAction::Update {
                relative_path,
                old_content_hash: row.content_hash.clone().unwrap_or_default(),
                new_content_hash: content_hash,
                last_seen_revision,
            },
            (action, _) => action,
        };
        // The row is claimed before the file exists: a pass that dies between
        // the write and its row leaves a file the next pass knows as its own,
        // not a local-only file that blocks the path for good.
        let claimed = kind != Some(PathKind::Mirrored);
        if claimed {
            state
                .mirror_state
                .upsert_entry(space_id, &relative_path, PathKind::Mirrored, None, None)
                .await?;
        }
        let work = vec![FsApplyWork { action, content }];
        let mut outcome = flush_apply_batch(root, work, &mut index, pass.policy).await?;
        outcome.compat_entries.splice(0..0, names);
        let written = pass.settle(outcome, Some(stage)).await?;
        if claimed && !written {
            match row {
                Some(row) => {
                    state
                        .mirror_state
                        .upsert_entry(
                            space_id,
                            &relative_path,
                            row.path_kind,
                            row.content_hash.as_deref(),
                            row.last_seen_revision.as_deref(),
                        )
                        .await?;
                }
                None => {
                    state
                        .mirror_state
                        .delete_entry(space_id, &relative_path)
                        .await?;
                }
            }
        }
    }
    Ok(pass.applied)
}

/// The state one [`apply_actions`] call threads through its batches.
struct Pass<'a> {
    state: &'a AppState,
    space_id: &'a str,
    root: &'a Path,
    policy: LocalNamePolicy,
    known_names: Vec<CompatEntry>,
    conflicts: HashMap<String, Vec<ConflictKind>>,
    applied: Applied,
}

impl Pass<'_> {
    async fn row_kind(&self, path: &str) -> Result<Option<PathKind>> {
        let row = self.state.mirror_state.get_entry(self.space_id, path);
        Ok(row.await?.map(|row| row.path_kind))
    }

    /// Stages the store copies of `stage` for release. Serving on: they stay
    /// and are served.
    async fn release(&self, stage: &Staged) -> Result<Vec<[u8; 32]>> {
        let service = &self.state.space_v2;
        if service.serving(self.space_id) || stage.hashes.is_empty() {
            return Ok(Vec::new());
        }
        service
            .stage_release(self.state, self.space_id, &stage.hashes)
            .await?;
        Ok(stage.hashes.clone())
    }

    /// Persists the rows, conflicts and name-map entries of `outcome`. `stage`
    /// is the content of the one file it wrote, whose store copy is released
    /// once the write is verified. Returns whether that file was written.
    async fn settle(&mut self, outcome: ApplyOutcome, stage: Option<Staged>) -> Result<bool> {
        let Self {
            state, space_id, ..
        } = *self;
        // A name that stays unmaterialised is planned again every pass; only
        // its first occurrence is news.
        let names: Vec<CompatEntry> = outcome
            .compat_entries
            .into_iter()
            .filter(|entry| !self.known_names.contains(entry))
            .collect();
        record_compat_entries(state, space_id, &names).await?;
        self.known_names.extend(names);

        let mut settled = Vec::new();
        let mut written = None;
        for result in &outcome.results {
            let path = &result.relative_path;
            match &result.kind {
                FsApplyResultKind::Success { .. } => {
                    settled.push(path.clone());
                    written = Some(path.clone());
                }
                FsApplyResultKind::DeleteSuccess | FsApplyResultKind::ForgetSuccess => {
                    settled.push(path.clone());
                }
                FsApplyResultKind::LocalPathBlocked { message } => {
                    self.applied.blocked += 1;
                    self.applied.failures.push(format!("{path}: {message}"));
                }
                FsApplyResultKind::NotMaterialized { message, .. }
                | FsApplyResultKind::Error { message } => {
                    self.applied.failures.push(format!("{path}: {message}"));
                }
            }
        }
        state
            .mirror_state
            .apply_batch(
                space_id,
                collect_sync_batch_ops(outcome.results, Vec::new()),
            )
            .await
            .with_context(|| format!("persist the mirror rows of {}", self.root.display()))?;
        for path in settled {
            for kind in self.conflicts.remove(&path).unwrap_or_default() {
                state
                    .mirror_state
                    .clear_conflict(space_id, &path, kind)
                    .await?;
            }
        }

        let (Some(path), Some(stage)) = (written, stage) else {
            return Ok(false);
        };
        let digest = *stage.digest.lock().unwrap_or_else(PoisonError::into_inner);
        let digest = digest.ok_or_else(|| anyhow!("{path}: plaintext hash was not computed"))?;
        state.space_v2.with_space(space_id, |slot| {
            slot.runtime.materialized.insert(path.clone(), digest);
        });
        let released = self.release(&stage).await?;
        self.applied.done.push(MaterializeOutcome {
            path,
            size: stage.size,
            plaintext_hash: digest,
            fetched: stage.fetched,
            released,
        });
        Ok(true)
    }
}

/// Whether something the mirror may not replace sits at `path`'s local name:
/// anything at all for a create, a directory for an update. The name-map rows
/// the lookup made are returned for persistence.
fn target_occupied(
    root: &Path,
    policy: &LocalNamePolicy,
    index: &mut NameMapIndex,
    path: &str,
    creates: bool,
) -> (bool, Vec<CompatEntry>) {
    let (Ok(root), Ok(wire)) = (
        SafeRoot::new(root),
        SafeRelativePath::parse(path.as_bytes()),
    ) else {
        // The apply step reports an unusable root or path.
        return (false, Vec::new());
    };
    let Ok(resolved) = resolve_wire_path(policy, index, &wire, |dir| root.list_dir(dir)) else {
        return (false, Vec::new());
    };
    let occupied = std::fs::symlink_metadata(root.canonical().join(resolved.local.to_path()))
        .is_ok_and(|meta| creates || meta.is_dir());
    (occupied, resolved.entries)
}

/// Completes the ciphertext of `entry` in the store and opens it as a
/// decrypting source, so memory stays bounded by one content chunk.
async fn stage_content(
    state: &AppState,
    entry: &ManifestEntry,
    owner: EndpointId,
) -> Result<(FsApplyContent, Staged)> {
    let EntryKind::File {
        size,
        content_key,
        ciphertexts,
        ..
    } = &entry.kind
    else {
        bail!("the snapshot holds no file here");
    };
    if ciphertexts.as_slice().is_empty() {
        let digest = Arc::new(Mutex::new(Some(plaintext_hash(b""))));
        return Ok((
            FsApplyContent::Empty,
            Staged {
                size: 0,
                hashes: Vec::new(),
                fetched: false,
                digest,
            },
        ));
    }
    let mut fetched = false;
    let mut parts = Vec::new();
    for reference in ciphertexts.as_slice() {
        let blob = Hash::from(reference.hash);
        let complete = || async {
            let status = state.blobs.blobs().status(blob).await;
            let status = status.context("probe content blob")?;
            anyhow::Ok(matches!(status, BlobStatus::Complete { size } if size == reference.size))
        };
        if !complete().await? {
            fetch_blob(state, owner, &reference.hash).await?;
            fetched = true;
            if !complete().await? {
                bail!(
                    "ciphertext {:02x?} is not complete in the store after fetch",
                    reference.hash
                );
            }
        }
        parts.push((blob, reference.size));
    }
    let source = DecryptedContentSource::new(state.blobs.clone(), parts, *content_key, *size)?;
    let stage = Staged {
        size: *size,
        hashes: ciphertexts.as_slice().iter().map(|r| r.hash).collect(),
        fetched,
        digest: source.plaintext_digest(),
    };
    Ok((FsApplyContent::Blob(Box::new(source)), stage))
}

/// Removes mirrored files through the shared apply step.
///
/// The row is what makes a file this mirror's own, so it goes only once the
/// file is gone: a refused removal keeps it and is retried, while a file the
/// user already replaced with something else counts as gone (SYNC-025).
fn remove_files(
    root_path: &Path,
    paths: Vec<String>,
    index: &mut NameMapIndex,
    policy: LocalNamePolicy,
) -> ApplyOutcome {
    let batch = paths
        .into_iter()
        .map(|relative_path| FsApplyWork {
            action: ReconciliationAction::Delete { relative_path },
            content: FsApplyContent::None,
        })
        .collect();
    let mut outcome = apply_batch_with_policy(root_path, batch, index, policy);
    let Ok(root) = SafeRoot::new(root_path) else {
        return outcome;
    };
    for result in &mut outcome.results {
        let Ok(wire) = SafeRelativePath::parse(result.relative_path.as_bytes()) else {
            continue;
        };
        if !matches!(result.kind, FsApplyResultKind::DeleteSuccess) {
            if !mirrored_file_is_gone(&root, &policy, index, &wire) {
                continue;
            }
            result.kind = FsApplyResultKind::DeleteSuccess;
            outcome
                .compat_entries
                .retain(|entry| entry.local_path.is_some() || entry.wire_path != wire.as_bytes());
        }
        prune_empty_parents(&root, &policy, index, &wire);
    }
    outcome
}

/// Whether nothing of the mirror's is left at `wire`: the file is missing, or
/// the user put a symlink or a directory in its place or in a parent's.
fn mirrored_file_is_gone(
    root: &SafeRoot,
    policy: &LocalNamePolicy,
    index: &mut NameMapIndex,
    wire: &SafeRelativePath,
) -> bool {
    let segments: Vec<&[u8]> = wire.segments().collect();
    for depth in 1..=segments.len() {
        let Ok(prefix) = SafeRelativePath::parse(&segments[..depth].join(&b'/')) else {
            return false;
        };
        let Ok(resolved) =
            resolve_wire_path(policy, index, &prefix, |parent| root.list_dir(parent))
        else {
            return false;
        };
        let local = root.canonical().join(resolved.local.to_path());
        match std::fs::symlink_metadata(local) {
            Ok(meta) if depth < segments.len() && meta.is_dir() => {}
            Ok(meta) if depth == segments.len() => return !meta.is_file(),
            Ok(_) => return true,
            Err(err) => {
                return matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                );
            }
        }
    }
    false
}

/// Removes the emptied parent directories of a removed file, deepest first,
/// stopping at the mirror root or at the first directory that is not empty.
fn prune_empty_parents(
    root: &SafeRoot,
    policy: &LocalNamePolicy,
    index: &mut NameMapIndex,
    wire: &SafeRelativePath,
) {
    let segments: Vec<&[u8]> = wire.segments().collect();
    for depth in (1..segments.len()).rev() {
        let Ok(parent) = SafeRelativePath::parse(&segments[..depth].join(&b'/')) else {
            return;
        };
        let Ok(resolved) = resolve_wire_path(policy, index, &parent, |dir| root.list_dir(dir))
        else {
            // A parent that is already gone does not keep its own parent.
            continue;
        };
        match root.remove_dir(&resolved.local) {
            Ok(()) => {}
            Err(crate::sync::ContainmentError::Io(err))
                if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return,
        }
    }
}

/// The holder's mirror root for `space_id`.
pub(super) async fn mirror_root(state: &AppState, space_id: &str) -> Result<PathBuf> {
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
    /// Set once the plaintext was read to its end; shared with the caller,
    /// because the apply step consumes the source.
    plaintext_digest: PlaintextDigest,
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
            plaintext_digest: PlaintextDigest::default(),
        })
    }

    fn plaintext_digest(&self) -> PlaintextDigest {
        self.plaintext_digest.clone()
    }

    fn open(&mut self) {
        self.hasher = blake3::Hasher::new();
        set_digest(&self.plaintext_digest, None);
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
                let digest = *self.hasher.finalize().as_bytes();
                set_digest(&self.plaintext_digest, Some(digest));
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
