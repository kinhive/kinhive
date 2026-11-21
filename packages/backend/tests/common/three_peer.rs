//! Helpers shared by the three-peer scenario tests.
//!
//! The scenarios assert observable outcomes only: mirror contents, document
//! entries, the content-provider registry and the per-provider download
//! statistics. Raw counters such as `contentProviders.total_hashes` are not
//! used — they count registry entries, not blobs a peer holds.

use std::collections::BTreeMap;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::StreamExt;
use iroh_docs::store::Query;

use super::support::{TestNode, wait_until};

/// Wait until `path` holds exactly `expected`.
pub async fn wait_for_file(path: &Path, expected: &[u8]) -> Result<()> {
    let path = path.to_path_buf();
    let expected = expected.to_vec();
    wait_until(Duration::from_secs(60), Duration::from_millis(250), || {
        let path = path.clone();
        let expected = expected.clone();
        async move { Ok(tokio::fs::read(&path).await.unwrap_or_default() == expected) }
    })
    .await
    .with_context(|| format!("{} never held the expected bytes", path.display()))
}

/// `file:` entries of the space's replica on `node`, as relative path -> content hash.
pub async fn doc_file_hashes(node: &TestNode, share_id: &str) -> Result<BTreeMap<String, String>> {
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let doc = node
        .state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("doc {share_id} is not open on this node"))?;
    let stream = doc
        .get_many(Query::single_latest_per_key().key_prefix("file:"))
        .await?;
    tokio::pin!(stream);
    let mut entries = BTreeMap::new();
    while let Some(entry) = stream.next().await {
        let entry = entry?;
        let relative_path = String::from_utf8_lossy(&entry.key()[5..]).into_owned();
        entries.insert(relative_path, entry.content_hash().to_string());
    }
    Ok(entries)
}

/// Wait until the space's replica carries a `file:` entry for `relative_path`.
pub async fn wait_for_doc_entry(
    node: &TestNode,
    share_id: &str,
    relative_path: &str,
) -> Result<()> {
    let share_id = share_id.to_owned();
    let relative_path = relative_path.to_owned();
    wait_until(Duration::from_secs(60), Duration::from_millis(250), || {
        let share_id = share_id.clone();
        let relative_path = relative_path.clone();
        async move {
            Ok(doc_file_hashes(node, &share_id)
                .await?
                .contains_key(&relative_path))
        }
    })
    .await
    .with_context(|| format!("doc never carried a file entry for {relative_path}"))
}

/// Content hash of `relative_path` in the space's replica on `node`.
pub async fn file_hash(
    node: &TestNode,
    share_id: &str,
    relative_path: &str,
) -> Result<iroh_blobs::Hash> {
    let entries = doc_file_hashes(node, share_id).await?;
    let raw = entries
        .get(relative_path)
        .with_context(|| format!("no file entry for {relative_path}"))?;
    Ok(iroh_blobs::Hash::from_str(raw)?)
}

/// Recursive snapshot of a mirror root: relative path -> bytes.
///
/// Local-only names (atomic-write staging temps, name-policy probes) are not
/// mirror entries — the watcher never publishes them and the name map never
/// maps onto them — but a scan can observe one beside its finished rename, so
/// the product's own predicate drops them. A stray file under a shared name
/// still shows up as an unexpected key, so tree equality covers both "the
/// content arrived" and "nothing half-written was left behind".
pub fn mirror_tree(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    Ok(scan_mirror(root)?.tree)
}

/// Wait until no local-only transient names remain under `root`.
///
/// `mirror_tree` hides those names from content assertions; this wait is the
/// bounded "no partial file was left behind" check — a staging name still on
/// disk when the bound expires is a leaked temp, not an in-flight write.
pub async fn wait_for_staging_drain(root: &Path) -> Result<()> {
    let root = root.to_path_buf();
    wait_until(Duration::from_secs(60), Duration::from_millis(250), || {
        let root = root.clone();
        async move { Ok(scan_mirror(&root)?.staging.is_empty()) }
    })
    .await
    .with_context(|| {
        format!(
            "staging names still present under {}: {:?}",
            root.display(),
            scan_mirror(&root).map(|s| s.staging).unwrap_or_default()
        )
    })
}

/// Mirror-root scan: the shared entries plus the local-only names seen.
struct MirrorScan {
    tree: BTreeMap<String, Vec<u8>>,
    staging: Vec<String>,
}

fn scan_mirror(root: &Path) -> Result<MirrorScan> {
    let mut scan = MirrorScan {
        tree: BTreeMap::new(),
        staging: Vec::new(),
    };
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        if kinhive_backend::sync::name_policy::is_local_only_name(
            entry.file_name().as_encoded_bytes(),
        ) {
            scan.staging.push(relative);
            continue;
        }
        scan.tree.insert(relative, std::fs::read(entry.path())?);
    }
    Ok(scan)
}

/// Fetch `hash` from `provider` over the blobs ALPN; the bytes land in
/// `requester`'s local store.
pub async fn fetch_blob_from(
    requester: &TestNode,
    provider: &TestNode,
    hash: iroh_blobs::Hash,
) -> Result<Vec<u8>> {
    let addr = iroh::EndpointAddr::from(provider.state.endpoint.id());
    let conn = requester
        .state
        .endpoint
        .connect(addr, iroh_blobs::ALPN)
        .await?;
    let remote = requester.state.blobs.remote();
    let request = iroh_blobs::protocol::GetRequest::blob(hash);
    tokio::time::timeout(
        Duration::from_secs(20),
        remote.execute_get(conn, request).complete(),
    )
    .await
    .map_err(|_| anyhow::anyhow!("blob fetch from {} timed out", provider.state.our_node_id))??;
    Ok(requester.state.blobs.get_bytes(hash).await?.to_vec())
}

/// `node`'s bound sockets as a dialable loopback address.
///
/// Test endpoints run with the relay and discovery disabled and bind wildcard
/// sockets, so a peer dialled by id alone carries no addresses.
pub fn loopback_addr(node: &TestNode) -> iroh::EndpointAddr {
    let mut addr = iroh::EndpointAddr::new(node.state.endpoint.id());
    for socket in node.state.endpoint.bound_sockets() {
        let ip = match socket.ip() {
            std::net::IpAddr::V4(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
            }
            std::net::IpAddr::V6(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
            }
            ip => ip,
        };
        addr = addr.with_ip_addr(std::net::SocketAddr::new(ip, socket.port()));
    }
    addr
}
