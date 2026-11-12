//! Re-share write forward: edge capabilities and downstream write application.
//!
//! This is the transitive special case of the write model: a node that joined a
//! Space (even read-only) may hand a downstream peer a `Write` edge, apply that
//! peer's operations in its own mirror domain, and republish them into the
//! shared namespace only when its own access is write. Every hop's admission is
//! an app-level capability evaluated per operation, so it stays revocable —
//! unlike a namespace secret, which can only be rotated away.
//!
//! Spec: specs/authorization.md § "Transitive Re-Share Write Forward"

use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use anyhow::Context as _;
use bytes::Bytes;
use iroh::Endpoint;
use iroh_blobs::{Hash, protocol::GetRequest};
use iroh_docs::api::DocsApi;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::AppState;
use crate::blob_auth::BlobShareIndex;
use crate::domain::edge_reducer::{EdgeCapability, EdgeEvent, ReshareEdge};
use crate::error::AppError;
use crate::services::share_service;
use crate::store::event_emitter::{edge_event, emit_one_strict, emit_strict};
use crate::store::mirror_state::{MirrorStateStore, PathKind};
use crate::store::ticket_store::SqliteTicketStore;
use crate::sync::blob_stream::BlobSource;
use crate::sync::safe_path::SafeRelativePath;
use crate::sync::{
    ContainmentError, LocalRelPath, NameMapIndex, SafeRoot, WriteMode, resolve_wire_path,
};

/// Bound on a single content fetch driven by a write op.
const CONTENT_FETCH_TIMEOUT: Duration = Duration::from_secs(30);

// ── Wire operation ───────────────────────────────────────────────────────────

/// What a downstream peer asks the re-sharer to do with one path.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReshareWriteKind {
    /// Create or replace the path with the referenced content.
    #[default]
    Put,
    /// Remove the path from the re-sharer's mirror domain.
    Delete,
}

/// One bounded write operation sent over the write-forward channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReshareWriteOp {
    pub space_id: String,
    pub relative_path: String,
    #[serde(default)]
    pub kind: ReshareWriteKind,
    /// Content of the path to put, addressed by hash. The sender must have
    /// registered `(space, hash)` in its own blob share index before sending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime_ms: Option<u64>,
}

impl ReshareWriteOp {
    /// A `put` op for `relative_path` holding `content_hash`.
    pub fn put(space_id: &str, relative_path: &str, content_hash: &str, size: u64) -> Self {
        Self {
            space_id: space_id.to_string(),
            relative_path: relative_path.to_string(),
            kind: ReshareWriteKind::Put,
            content_hash: Some(content_hash.to_string()),
            size,
            mtime_ms: None,
        }
    }

    /// A `delete` op for `relative_path`.
    pub fn delete(space_id: &str, relative_path: &str) -> Self {
        Self {
            space_id: space_id.to_string(),
            relative_path: relative_path.to_string(),
            kind: ReshareWriteKind::Delete,
            content_hash: None,
            size: 0,
            mtime_ms: None,
        }
    }
}

/// Result of one applied downstream write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedWrite {
    pub relative_path: String,
    pub content_hash: Option<String>,
    /// The edge's provenance author: the local identity this change is recorded
    /// against.
    pub provenance_author: String,
    /// Whether the change also entered the shared namespace.
    pub propagated_upstream: bool,
}

// ── Errors ───────────────────────────────────────────────────────────────────

#[derive(Debug)]
pub enum ReshareError {
    /// The connecting peer holds no live write edge for the named Space.
    NoActiveWriteEdge,
    /// The node holds no mirror root for the Space.
    UnknownSpaceRoot(String),
    /// The path fails the `SafeRelativePath` rules or escapes the root.
    UnsafePath(String),
    /// The referenced content is not available from the sender.
    ContentUnavailable(String),
    Io(String),
    Store(String),
}

impl std::fmt::Display for ReshareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoActiveWriteEdge => f.write_str("no active write edge for this space"),
            Self::UnknownSpaceRoot(space) => write!(f, "no mirror root for space {space}"),
            Self::UnsafePath(path) => write!(f, "unsafe relative path: {path}"),
            Self::ContentUnavailable(hash) => write!(f, "content {hash} is unavailable"),
            Self::Io(err) => write!(f, "write-forward i/o error: {err}"),
            Self::Store(err) => write!(f, "write-forward store error: {err}"),
        }
    }
}

impl std::error::Error for ReshareError {}

impl ReshareError {
    /// Stable wire code, so a denial is not confused with a transient failure.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoActiveWriteEdge => "noActiveWriteEdge",
            Self::UnknownSpaceRoot(_) => "unknownSpaceRoot",
            Self::UnsafePath(_) => "unsafePath",
            Self::ContentUnavailable(_) => "contentUnavailable",
            Self::Io(_) => "io",
            Self::Store(_) => "store",
        }
    }
}

// ── Runtime dependencies ─────────────────────────────────────────────────────

/// The store and transport handles a write op is applied with.
///
/// Bundled so the protocol handler can apply an op without holding the whole
/// [`AppState`] (the Iroh router is built before `AppState` exists).
#[derive(Clone, Copy)]
pub struct ReshareRuntime<'a> {
    pub ticket_store: &'a SqliteTicketStore,
    pub mirror_state: &'a MirrorStateStore,
    pub blob_share_index: &'a BlobShareIndex,
    pub docs: &'a DocsApi,
    pub blobs: &'a iroh_blobs::api::Store,
    pub endpoint: &'a Endpoint,
}

// ── Edge issuance ────────────────────────────────────────────────────────────

/// Record a re-share edge offer for an invite's entitlement.
///
/// The grantee is not known until the entitlement is claimed, so the offer
/// records everything else: the Space, the capability and the local author that
/// downstream-origin changes will be recorded against.
///
/// No ownership check is made: a node may offer an edge for any Space it knows
/// locally, which is what lets a read-only joiner pass write access on.
pub async fn offer_reshare_edge(
    state: &AppState,
    space_id: &str,
    capability: EdgeCapability,
    entitlement_id: Option<String>,
) -> Result<ReshareEdge, AppError> {
    // A re-used entitlement (an existing pending ticket) keeps the edge it was
    // offered with rather than accumulating offers for one claimant.
    if let Some(entitlement) = entitlement_id.as_deref()
        && let Ok(Some(existing)) = state.ticket_store.edge_for_entitlement(entitlement).await
        && existing.active
    {
        return Ok(existing);
    }

    let provenance_author = match share_service::resolve_space_author(state, space_id).await {
        Ok(author) => author.to_string(),
        Err(_) => state
            .docs
            .author_create()
            .await
            .map_err(|e| AppError::internal(format!("failed to create edge author: {e}")))?
            .to_string(),
    };

    let edge = ReshareEdge {
        edge_id: uuid::Uuid::new_v4().to_string(),
        space_id: space_id.to_string(),
        capability,
        provenance_author: provenance_author.clone(),
        entitlement_id: entitlement_id.clone(),
        grantee_node_id: None,
        active: true,
    };

    let event = edge_event(
        &edge.edge_id,
        EdgeEvent::EdgeOffered {
            edge_id: edge.edge_id.clone(),
            space_id: space_id.to_string(),
            capability,
            provenance_author,
            entitlement_id,
        },
    );
    emit_one_strict(&state.ticket_store, event)
        .await
        .map_err(|e| AppError::internal(format!("failed to record re-share edge: {e}")))?;

    Ok(edge)
}

/// Revoke an edge. The next operation on the channel is denied; nothing is
/// cascaded to edges this node did not issue.
pub async fn revoke_reshare_edge(state: &AppState, edge_id: &str) -> Result<(), AppError> {
    emit_one_strict(
        &state.ticket_store,
        edge_event(
            edge_id,
            EdgeEvent::EdgeRevoked {
                edge_id: edge_id.to_string(),
            },
        ),
    )
    .await
    .map_err(|e| AppError::internal(format!("failed to revoke re-share edge: {e}")))
}

// ── Write application ────────────────────────────────────────────────────────

/// Apply one downstream write op in this node's own mirror domain.
///
/// The edge is the caller's admission decision: this function assumes an active
/// write edge toward the sender has already been resolved.
pub async fn apply_downstream_write(
    runtime: ReshareRuntime<'_>,
    edge: &ReshareEdge,
    op: &ReshareWriteOp,
) -> Result<AppliedWrite, ReshareError> {
    let safe = SafeRelativePath::parse(op.relative_path.as_bytes())
        .map_err(|err| ReshareError::UnsafePath(format!("{}: {err}", op.relative_path)))?;
    let relative = safe.to_display();

    let root = runtime
        .mirror_state
        .get_read_mirror_root(&edge.space_id)
        .await
        .map_err(|err| ReshareError::Store(err.to_string()))?
        .ok_or_else(|| ReshareError::UnknownSpaceRoot(edge.space_id.clone()))?;
    let root = PathBuf::from(root);
    if !crate::fs::is_writable_root(&root) {
        return Err(ReshareError::Io(format!(
            "mirror root for space {} is not writable",
            edge.space_id
        )));
    }
    let rows = runtime
        .mirror_state
        .list_name_map(&edge.space_id)
        .await
        .map_err(|err| ReshareError::Store(err.to_string()))?;
    let mut name_index = NameMapIndex::from_rows(rows);
    let safe_root = SafeRoot::new(&root)
        .map_err(|err| ReshareError::Io(format!("failed to resolve mirror root: {err}")))?;
    let policy = runtime
        .mirror_state
        .local_name_policy_for_root(&edge.space_id, safe_root.canonical());
    let resolved = resolve_wire_path(&policy, &mut name_index, &safe, |parent| {
        safe_root.list_dir(parent)
    })
    .map_err(|err| match err {
        ContainmentError::EscapesRoot(_) | ContainmentError::SymlinkRefused(_) => {
            ReshareError::UnsafePath(format!("{}: containment refused", op.relative_path))
        }
        other => ReshareError::Io(format!("failed to resolve {relative}: {other}")),
    })?;
    let local: LocalRelPath = resolved.local;

    let applied = match op.kind {
        ReshareWriteKind::Delete => {
            let canonical_root = safe_root.canonical().to_path_buf();
            let local_for_delete = local.clone();
            let del_res = tokio::task::spawn_blocking(move || {
                let root = SafeRoot::new(&canonical_root).map_err(ContainmentError::Io)?;
                root.remove_file(&local_for_delete)
            })
            .await
            .map_err(|err| ReshareError::Io(format!("failed to join file removal: {err}")))?;
            match del_res {
                Ok(()) => {}
                Err(ContainmentError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(ContainmentError::EscapesRoot(_) | ContainmentError::SymlinkRefused(_)) => {
                    return Err(ReshareError::UnsafePath(format!(
                        "{}: containment refused",
                        op.relative_path
                    )));
                }
                Err(err) => {
                    return Err(ReshareError::Io(format!(
                        "failed to remove {relative}: {err}"
                    )));
                }
            }
            runtime
                .mirror_state
                .delete_entry(&edge.space_id, &relative)
                .await
                .map_err(|err| ReshareError::Store(err.to_string()))?;
            let propagated = propagate_upstream_delete(runtime, &edge.space_id, &relative).await?;

            AppliedWrite {
                relative_path: relative.clone(),
                content_hash: None,
                provenance_author: edge.provenance_author.clone(),
                propagated_upstream: propagated,
            }
        }

        ReshareWriteKind::Put => {
            let raw = op
                .content_hash
                .as_deref()
                .ok_or_else(|| ReshareError::ContentUnavailable("put without a hash".into()))?;
            let hash = Hash::from_str(raw)
                .map_err(|_| ReshareError::ContentUnavailable(raw.to_string()))?;
            let actual_size = stage_content(runtime, edge, hash).await?;
            if op.size != 0 && op.size != actual_size {
                return Err(ReshareError::ContentUnavailable(format!(
                    "{raw} is {actual_size} bytes, op declares {}",
                    op.size
                )));
            }

            let mut blob_source = BlobSource::new(runtime.blobs.clone(), hash, actual_size)
                .map_err(|err| ReshareError::Io(err.to_string()))?;
            let canonical_root = safe_root.canonical().to_path_buf();
            let local_for_put = local.clone();
            let write_res = tokio::task::spawn_blocking(move || {
                let root = SafeRoot::new(&canonical_root).map_err(ContainmentError::Io)?;
                if let Some(parent) = local_for_put.parent() {
                    root.ensure_dir_all(&parent)?;
                }
                root.write_atomic_from_chunks(&local_for_put, &mut blob_source, WriteMode::Replace)
            })
            .await
            .map_err(|err| ReshareError::Io(format!("failed to join file write: {err}")))?;
            match write_res {
                Ok(()) => {}
                Err(ContainmentError::EscapesRoot(_) | ContainmentError::SymlinkRefused(_)) => {
                    return Err(ReshareError::UnsafePath(format!(
                        "{}: containment refused",
                        op.relative_path
                    )));
                }
                Err(err) => {
                    return Err(ReshareError::Io(format!(
                        "failed to write {relative}: {err}"
                    )));
                }
            }

            for entry in &resolved.entries {
                runtime
                    .mirror_state
                    .upsert_name_map(&edge.space_id, entry)
                    .await
                    .map_err(|err| ReshareError::Store(err.to_string()))?;
            }

            // The content is served from this node too, so a downstream reader
            // never has to reach the original writer.
            runtime
                .blob_share_index
                .register_batch(&[hash], &edge.space_id)
                .await;
            runtime
                .mirror_state
                .upsert_entry(
                    &edge.space_id,
                    &relative,
                    PathKind::Mirrored,
                    Some(raw),
                    None,
                )
                .await
                .map_err(|err| ReshareError::Store(err.to_string()))?;

            let propagated = propagate_upstream_write(
                runtime,
                &edge.space_id,
                &relative,
                hash,
                actual_size,
                op.mtime_ms,
            )
            .await?;

            AppliedWrite {
                relative_path: relative.clone(),
                content_hash: Some(raw.to_string()),
                provenance_author: edge.provenance_author.clone(),
                propagated_upstream: propagated.is_some(),
            }
        }
    };

    let mut events = vec![edge_event(
        &edge.edge_id,
        EdgeEvent::DownstreamWriteApplied {
            edge_id: edge.edge_id.clone(),
            relative_path: applied.relative_path.clone(),
            content_hash: applied.content_hash.clone(),
            author: applied.provenance_author.clone(),
        },
    )];
    if applied.propagated_upstream {
        events.push(edge_event(
            &edge.edge_id,
            EdgeEvent::UpstreamWriteRepublished {
                edge_id: edge.edge_id.clone(),
                relative_path: applied.relative_path.clone(),
            },
        ));
    }
    emit_strict(runtime.ticket_store, &events)
        .await
        .map_err(|err| ReshareError::Store(err.to_string()))?;

    Ok(applied)
}

/// Publish a downstream-origin change into the shared namespace, if this node
/// holds write access there.
///
/// The gate is the per-space author: it exists only for a node that owns or
/// joined the Space with write access, so a read-only re-sharer has no upward
/// path at all. Returns the file entry's content hash when the change was
/// republished.
pub async fn propagate_upstream_write(
    runtime: ReshareRuntime<'_>,
    space_id: &str,
    relative_path: &str,
    content_hash: Hash,
    content_size: u64,
    mtime_ms: Option<u64>,
) -> Result<Option<String>, ReshareError> {
    let Ok(author) = share_service::resolve_space_author_from(runtime.mirror_state, space_id).await
    else {
        debug!(
            space = %space_id,
            path = %relative_path,
            "no per-space author: downstream write stays in the local domain"
        );
        return Ok(None);
    };

    let parsed_space_id = crate::domain::space::SpaceId::from_str(space_id)
        .map_err(|_| ReshareError::UnknownSpaceRoot(space_id.to_string()))?;
    let Some(doc) = runtime
        .docs
        .open(crate::doc_keys::namespace_from_space_id(parsed_space_id))
        .await
        .map_err(|err| ReshareError::Store(err.to_string()))?
    else {
        return Ok(None);
    };

    // Empty files travel as a one-byte sentinel plus a truthful `size` in the
    // metadata entry, matching the watcher's publishing convention; non-empty
    // files point straight at the already-staged blob hash without loading the
    // whole file into RAM.
    let file_key = Bytes::from(crate::doc_keys::file_key_bytes(relative_path.as_bytes()));
    let file_hash = if content_size == 0 {
        doc.set_bytes(author, file_key, Bytes::from_static(b"\x00"))
            .await
            .map_err(|err| {
                ReshareError::Store(format!("failed to publish {relative_path}: {err}"))
            })?
    } else {
        doc.set_hash(author, file_key, content_hash, content_size)
            .await
            .map_err(|err| {
                ReshareError::Store(format!("failed to publish {relative_path}: {err}"))
            })?;
        content_hash
    };

    let metadata = serde_json::json!({
        "size": content_size,
        "mtimeMs": mtime_ms.unwrap_or_else(now_millis),
    })
    .to_string();
    let meta_hash = doc
        .set_bytes(
            author,
            Bytes::from(crate::doc_keys::meta_file_key_bytes(
                relative_path.as_bytes(),
            )),
            Bytes::from(metadata.into_bytes()),
        )
        .await
        .map_err(|err| {
            ReshareError::Store(format!(
                "failed to publish metadata for {relative_path}: {err}"
            ))
        })?;

    runtime
        .blob_share_index
        .register_batch(&[file_hash, meta_hash], space_id)
        .await;

    Ok(Some(file_hash.to_string()))
}

/// Remove a downstream-origin change from the shared namespace, when this node
/// holds write access there.
///
/// Returns whether the removal was republished; the same per-space author gate
/// as [`propagate_upstream_write`] decides it.
pub async fn propagate_upstream_delete(
    runtime: ReshareRuntime<'_>,
    space_id: &str,
    relative_path: &str,
) -> Result<bool, ReshareError> {
    let Ok(author) = share_service::resolve_space_author_from(runtime.mirror_state, space_id).await
    else {
        return Ok(false);
    };

    let parsed_space_id = crate::domain::space::SpaceId::from_str(space_id)
        .map_err(|_| ReshareError::UnknownSpaceRoot(space_id.to_string()))?;
    let Some(doc) = runtime
        .docs
        .open(crate::doc_keys::namespace_from_space_id(parsed_space_id))
        .await
        .map_err(|err| ReshareError::Store(err.to_string()))?
    else {
        return Ok(false);
    };

    doc.del(
        author,
        Bytes::from(crate::doc_keys::file_key_bytes(relative_path.as_bytes())),
    )
    .await
    .map_err(|err| ReshareError::Store(format!("failed to remove {relative_path}: {err}")))?;
    doc.del(
        author,
        Bytes::from(crate::doc_keys::meta_file_key_bytes(
            relative_path.as_bytes(),
        )),
    )
    .await
    .map_err(|err| {
        ReshareError::Store(format!(
            "failed to remove metadata for {relative_path}: {err}"
        ))
    })?;

    Ok(true)
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Stage content for a write op in the local blob store and return its complete
/// byte size: checks the local store first, then fetches from the sending peer
/// without materializing the blob into RAM.
async fn stage_content(
    runtime: ReshareRuntime<'_>,
    edge: &ReshareEdge,
    hash: Hash,
) -> Result<u64, ReshareError> {
    use iroh_blobs::api::proto::BlobStatus;

    if let Ok(BlobStatus::Complete { size }) = runtime.blobs.status(hash).await {
        return Ok(size);
    }

    let peer_id = edge
        .grantee_node_id
        .as_deref()
        .ok_or_else(|| ReshareError::ContentUnavailable(hash.to_string()))?;
    let endpoint_id = peer_id
        .parse::<iroh::EndpointId>()
        .map_err(|_| ReshareError::ContentUnavailable(format!("invalid edge grantee {peer_id}")))?;

    let fetch = async {
        let conn = runtime
            .endpoint
            .connect(iroh::EndpointAddr::from(endpoint_id), iroh_blobs::ALPN)
            .await
            .context("connect provider")?;
        runtime
            .blobs
            .remote()
            .execute_get(conn, GetRequest::blob(hash))
            .complete()
            .await
            .context("fetch content")?;
        Ok::<(), anyhow::Error>(())
    };
    match tokio::time::timeout(CONTENT_FETCH_TIMEOUT, fetch).await {
        Ok(Ok(_)) => match runtime.blobs.status(hash).await {
            Ok(BlobStatus::Complete { size }) => Ok(size),
            Ok(other) => Err(ReshareError::ContentUnavailable(format!(
                "{hash}: incomplete after fetch ({other:?})"
            ))),
            Err(err) => Err(ReshareError::ContentUnavailable(format!("{hash}: {err}"))),
        },
        Ok(Err(err)) => {
            warn!(hash = %hash, peer = %peer_id, error = %err, "write-forward content fetch failed");
            Err(ReshareError::ContentUnavailable(format!("{hash}: {err}")))
        }
        Err(_) => Err(ReshareError::ContentUnavailable(format!(
            "{hash}: fetch timed out"
        ))),
    }
}
