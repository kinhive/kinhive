use std::{collections::HashMap, path::PathBuf, str::FromStr, sync::Arc};

use anyhow::Context;
use iroh::EndpointId;
use iroh_docs::NamespaceId;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Read,
    Write,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum CapabilityFile {
    Read,
    Write,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PermissionsFile {
    peers: HashMap<String, HashMap<String, CapabilityFile>>,
}

/// Tracks peer → share → capability mappings for API-layer permission enforcement.
/// Updated when peers join shares via shareJoin.
#[derive(Debug)]
pub struct PermissionStore {
    // peer_id → (share_id → capability)
    permissions: Arc<RwLock<HashMap<EndpointId, HashMap<NamespaceId, Capability>>>>,
    path: PathBuf,
}

impl PermissionStore {
    pub async fn load(path: PathBuf) -> anyhow::Result<Self> {
        let permissions = if tokio::fs::try_exists(&path).await? {
            let bytes = tokio::fs::read(&path).await?;
            let file: PermissionsFile = serde_json::from_slice(&bytes)?;
            Self::decode_permissions(file)?
        } else {
            HashMap::new()
        };

        Ok(Self {
            permissions: Arc::new(RwLock::new(permissions)),
            path,
        })
    }

    /// Record that a peer joined a share with a specific capability.
    pub async fn grant(&self, peer_id: EndpointId, share_id: NamespaceId, capability: Capability) {
        let mut perms = self.permissions.write().await;
        perms
            .entry(peer_id)
            .or_insert_with(HashMap::new)
            .insert(share_id, capability);
        if let Err(err) = self.persist_locked(&perms).await {
            eprintln!("[permissions] Failed to persist permissions: {}", err);
        }
    }

    /// Record one capability grant for each peer in `peer_ids` for the same share.
    pub async fn grant_many<I>(&self, peer_ids: I, share_id: NamespaceId, capability: Capability)
    where
        I: IntoIterator<Item = EndpointId>,
    {
        let mut perms = self.permissions.write().await;

        for peer_id in peer_ids {
            perms
                .entry(peer_id)
                .or_insert_with(HashMap::new)
                .insert(share_id, capability);
        }

        if let Err(err) = self.persist_locked(&perms).await {
            eprintln!("[permissions] Failed to persist permissions: {}", err);
        }
    }

    /// Remove all recorded grants for a peer.
    pub async fn revoke_peer(&self, peer_id: EndpointId) -> bool {
        let mut perms = self.permissions.write().await;
        let removed = perms.remove(&peer_id).is_some();
        if removed && let Err(err) = self.persist_locked(&perms).await {
            eprintln!("[permissions] Failed to persist permissions: {}", err);
        }
        removed
    }

    /// Check if a peer has at least the specified capability for a share.
    pub async fn can_access(
        &self,
        peer_id: EndpointId,
        share_id: NamespaceId,
        required: Capability,
    ) -> bool {
        let perms = self.permissions.read().await;
        match perms.get(&peer_id) {
            None => false,
            Some(shares) => match shares.get(&share_id) {
                None => false,
                Some(cap) => {
                    // Read can satisfy Read; Write can satisfy both
                    match (required, *cap) {
                        (Capability::Read, _) => true,
                        (Capability::Write, Capability::Write) => true,
                        (Capability::Write, Capability::Read) => false,
                    }
                }
            },
        }
    }

    /// Return a snapshot mapping peer_id string -> number of granted shares.
    pub async fn peer_share_counts(&self) -> HashMap<String, usize> {
        let perms = self.permissions.read().await;
        perms
            .iter()
            .map(|(peer, shares)| (peer.to_string(), shares.len()))
            .collect()
    }

    /// Return mapping peer_id string -> [(share_id string, capability)].
    pub async fn peer_share_capabilities(&self) -> HashMap<String, Vec<(String, Capability)>> {
        let perms = self.permissions.read().await;
        perms
            .iter()
            .map(|(peer, shares)| {
                let entries = shares
                    .iter()
                    .map(|(share_id, cap)| (share_id.to_string(), *cap))
                    .collect();
                (peer.to_string(), entries)
            })
            .collect()
    }

    /// Return peers that currently have grants for a specific share.
    pub async fn peers_for_share(&self, share_id: NamespaceId) -> Vec<(String, Capability)> {
        let perms = self.permissions.read().await;
        perms
            .iter()
            .filter_map(|(peer_id, shares)| {
                shares
                    .get(&share_id)
                    .map(|capability| (peer_id.to_string(), *capability))
            })
            .collect()
    }

    fn decode_permissions(
        file: PermissionsFile,
    ) -> anyhow::Result<HashMap<EndpointId, HashMap<NamespaceId, Capability>>> {
        let mut out = HashMap::new();

        for (peer_id_str, shares) in file.peers {
            let peer_id = EndpointId::from_str(&peer_id_str)
                .with_context(|| format!("invalid peer id in permissions file: {peer_id_str}"))?;

            let mut peer_shares = HashMap::new();
            for (share_id_str, cap) in shares {
                let share_id = NamespaceId::from_str(&share_id_str).with_context(|| {
                    format!("invalid share id in permissions file: {share_id_str}")
                })?;
                peer_shares.insert(
                    share_id,
                    match cap {
                        CapabilityFile::Read => Capability::Read,
                        CapabilityFile::Write => Capability::Write,
                    },
                );
            }

            out.insert(peer_id, peer_shares);
        }

        Ok(out)
    }

    async fn persist_locked(
        &self,
        permissions: &HashMap<EndpointId, HashMap<NamespaceId, Capability>>,
    ) -> anyhow::Result<()> {
        let mut peers = HashMap::new();

        for (peer_id, shares) in permissions {
            let mut share_caps = HashMap::new();
            for (share_id, capability) in shares {
                let serialized = match capability {
                    Capability::Read => CapabilityFile::Read,
                    Capability::Write => CapabilityFile::Write,
                };
                share_caps.insert(share_id.to_string(), serialized);
            }
            peers.insert(peer_id.to_string(), share_caps);
        }

        let payload = serde_json::to_vec_pretty(&PermissionsFile { peers })?;

        if let Some(parent) = self.path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        tokio::fs::write(&self.path, payload).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(seed: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[seed; 32]).public()
    }

    fn make_share_id(seed: u8) -> NamespaceId {
        let public = iroh::SecretKey::from_bytes(&[seed; 32]).public();
        NamespaceId::from_str(&public.to_string()).expect("valid namespace id")
    }

    #[tokio::test]
    async fn persists_and_restores_permissions() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("permissions.json");
        let share = make_share_id(11);

        let store = PermissionStore::load(path.clone())
            .await
            .expect("load store");
        store.grant(peer(1), share, Capability::Write).await;
        store.grant(peer(2), share, Capability::Read).await;

        let reloaded = PermissionStore::load(path).await.expect("reload store");

        assert!(reloaded.can_access(peer(1), share, Capability::Write).await);
        assert!(reloaded.can_access(peer(2), share, Capability::Read).await);
        assert!(!reloaded.can_access(peer(2), share, Capability::Write).await);
    }

    #[tokio::test]
    async fn grant_many_persists_all_peers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("permissions.json");
        let share = make_share_id(22);

        let store = PermissionStore::load(path.clone())
            .await
            .expect("load store");
        store
            .grant_many([peer(3), peer(4), peer(5)], share, Capability::Read)
            .await;

        let reloaded = PermissionStore::load(path).await.expect("reload store");
        for p in [peer(3), peer(4), peer(5)] {
            assert!(reloaded.can_access(p, share, Capability::Read).await);
        }
    }
}
