use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use iroh::EndpointId;
use iroh_docs::NamespaceId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Read,
    Write,
}

/// Tracks peer → share → capability mappings for API-layer permission enforcement.
/// Updated when peers join shares via shareJoin.
#[derive(Debug)]
pub struct PermissionStore {
    // peer_id → (share_id → capability)
    permissions: Arc<RwLock<HashMap<EndpointId, HashMap<NamespaceId, Capability>>>>,
}

impl PermissionStore {
    pub fn new() -> Self {
        Self {
            permissions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Record that a peer joined a share with a specific capability.
    pub async fn grant(
        &self,
        peer_id: EndpointId,
        share_id: NamespaceId,
        capability: Capability,
    ) {
        let mut perms = self.permissions.write().await;
        perms
            .entry(peer_id)
            .or_insert_with(HashMap::new)
            .insert(share_id, capability);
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
}
