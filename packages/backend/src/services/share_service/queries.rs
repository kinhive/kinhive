//! Read-only lookups: document keys, manifest sizes, space listing and per-space authors.

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::str::FromStr;

use futures_util::StreamExt;
use iroh_blobs::api::Store as BlobsStore;
use iroh_docs::api::DocsApi;
use iroh_docs::store::Query;

use crate::AppState;

/// Low-level metadata helper (used at startup before AppState is built).
///
/// Reads the blob from the local store only: `meta:` entries stage during
/// replica sync on every space, including joined ones
/// (`join_pipeline::joined_space_policy`).
pub async fn read_meta(
    docs: &DocsApi,
    blobs: &BlobsStore,
    doc_id: &crate::domain::space::SpaceId,
    key: &str,
) -> Option<String> {
    let doc = docs
        .open(crate::doc_keys::namespace_from_space_id(*doc_id))
        .await
        .ok()??;
    let entry = doc
        .get_one(Query::single_latest_per_key().key_exact(key))
        .await
        .ok()??;
    let bytes = blobs.get_bytes(entry.content_hash()).await.ok()?;
    String::from_utf8(bytes.to_vec()).ok()
}

pub async fn read_doc_string_key(
    state: &AppState,
    doc_id: &crate::domain::space::SpaceId,
    key: &str,
) -> Option<String> {
    read_meta(&state.docs, &state.blobs, doc_id, key).await
}

/// Map each relative path to its true byte size from `meta:file:` entries.
///
/// The watcher stores a 1-byte `\x00` sentinel for empty files, so the reader
/// uses this size to write a real 0-byte file. A genuine 1-byte `\x00` file is
/// indistinguishable on the wire; the size field disambiguates it.
pub async fn fetch_meta_sizes(
    doc: &iroh_docs::api::Doc,
    blobs: &BlobsStore,
) -> HashMap<String, u64> {
    let mut sizes: HashMap<String, u64> = HashMap::new();
    let meta_query = Query::single_latest_per_key().key_prefix(crate::doc_keys::META_FILE_PREFIX);
    let Ok(stream) = doc.get_many(meta_query).await else {
        return sizes;
    };
    tokio::pin!(stream);
    while let Some(Ok(entry)) = stream.next().await {
        let Some(rel) = crate::doc_keys::meta_file_key_payload(entry.key()) else {
            continue;
        };
        // Only exact UTF-8 payloads can be matched against the String-keyed
        // manifest later; a lossy decode would alias distinct wire paths onto
        // one size entry.
        let Ok(rel) = std::str::from_utf8(rel) else {
            continue;
        };
        if !rel.is_empty()
            && let Ok(raw) = blobs.get_bytes(entry.content_hash()).await
            && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&raw)
            && let Some(sz) = val["size"].as_u64()
        {
            sizes.insert(rel.to_owned(), sz);
        }
    }
    sizes
}

/// List all locally-known spaces as domain objects.
pub async fn list_spaces(state: &AppState) -> Vec<crate::domain::space::Space> {
    use crate::domain::space::Space;

    let mut spaces = Vec::new();

    let removed_share_ids = match state.ticket_store.removed_share_ids().await {
        Ok(ids) => ids,
        Err(err) => {
            tracing::error!(error = %err, "failed to load the removal projection for space listing");
            BTreeSet::new()
        }
    };

    if let Ok(mut stream) = state.docs.list().await {
        while let Some(Ok((doc_id, capability))) = stream.next().await {
            let space_id = crate::doc_keys::space_id_from_namespace(doc_id);
            let share_id_str = space_id.to_string();
            if removed_share_ids.contains(&share_id_str) {
                continue;
            }
            let name = read_doc_string_key(state, &space_id, crate::doc_keys::META_NAME).await;
            let created_at =
                read_doc_string_key(state, &space_id, crate::doc_keys::META_CREATED_AT).await;

            let root_path = match state.mirror_state.get_read_mirror_root(&share_id_str).await {
                Ok(Some(local_root)) => Some(local_root),
                _ => read_doc_string_key(state, &space_id, crate::doc_keys::META_ROOT_PATH).await,
            };

            spaces.push(Space {
                id: space_id,
                name,
                created_at,
                root_path: root_path.map(std::path::PathBuf::from),
                capability: crate::doc_keys::space_capability_from_kind(capability),
            });
        }
    }

    // v2 Spaces have no docs namespace: list them from the v2 service.
    for (space_id_str, space) in state.space_v2.spaces_snapshot() {
        if !space.state.is_v2() || space.state.purged || removed_share_ids.contains(&space_id_str) {
            continue;
        }
        let Ok(space_id) = crate::domain::space::SpaceId::from_str(&space_id_str) else {
            continue;
        };
        let is_owner = state.space_v2.is_owner(&space_id_str);
        let root_path = if is_owner {
            space.state.root_path.clone().map(std::path::PathBuf::from)
        } else {
            match state.mirror_state.get_read_mirror_root(&space_id_str).await {
                Ok(Some(local_root)) => Some(std::path::PathBuf::from(local_root)),
                _ => space
                    .state
                    .join
                    .as_ref()
                    .and_then(|join| join.root_path.clone())
                    .map(std::path::PathBuf::from),
            }
        };
        spaces.push(Space {
            id: space_id,
            name: (!space.state.name.is_empty()).then(|| space.state.name.clone()),
            created_at: (!space.state.created_at.is_empty())
                .then(|| space.state.created_at.clone()),
            root_path,
            capability: if is_owner {
                crate::domain::space::SpaceCapability::Write
            } else {
                crate::domain::space::SpaceCapability::Read
            },
        });
    }

    spaces
}

/// Resolve the AuthorId for a given space from the `space_authors` table.
///
/// Every space must have a per-space author. Missing entries are an error.
pub async fn resolve_space_author(
    state: &AppState,
    share_id: &str,
) -> anyhow::Result<iroh_docs::AuthorId> {
    resolve_space_author_from(&state.mirror_state, share_id).await
}

/// Resolve the per-space author from the mirror state alone.
///
/// Presence of this author is the local write identity for the Space: an owner
/// and a write joiner have one, a read-only joiner does not.
pub async fn resolve_space_author_from(
    mirror_state: &crate::store::mirror_state::MirrorStateStore,
    share_id: &str,
) -> anyhow::Result<iroh_docs::AuthorId> {
    let author_str = mirror_state
        .get_space_author(share_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no per-space author found for space {share_id}"))?;
    author_str
        .parse::<iroh_docs::AuthorId>()
        .map_err(|e| anyhow::anyhow!("invalid stored AuthorId: {e}"))
}
