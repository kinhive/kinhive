use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum GrantCapability {
    Read,
    Write,
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredPeerGrant {
    pub node_id: String,
    pub share_id: String,
    pub capability: GrantCapability,
    pub granted_via_entitlement_id: Option<String>,
    pub granted_at: String,
    pub updated_at: String,
    /// The grant's stable id; empty for a grant created before the record
    /// existed.
    pub grant_id: String,
    /// The grant's current epoch.
    pub epoch: u64,
}
