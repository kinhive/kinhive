//! HTTP API request/response types shared across handler modules.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::entitlement_store::StoredEntitlement;
use crate::ticket_policy::{TicketConstraints, TicketStatus, constraints_display_label};
use crate::ticket_store::{StoredIssuedTicket, StoredJoinedTicket};

// ── Ticket records ───────────────────────────────────────────────────────────

#[derive(Serialize, Clone, ToSchema)]
pub struct IssuedTicketRecord {
    pub id: String,
    #[serde(rename = "shareId")]
    pub share_id: String,
    pub mode: String,
    pub ticket: String,
    pub status: TicketStatus,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: Option<String>,
    #[serde(rename = "useCount")]
    pub use_count: u64,
    pub constraints: TicketConstraints,
    #[serde(rename = "constraintsLabel")]
    pub constraints_label: String,
}

#[derive(Serialize, Clone, ToSchema)]
pub struct JoinedTicketRecord {
    pub id: String,
    #[serde(rename = "shareId")]
    pub share_id: String,
    pub ticket: String,
    #[serde(rename = "joinedAt")]
    pub joined_at: String,
    #[serde(rename = "rootPath")]
    pub root_path: Option<String>,
    #[serde(rename = "issuedTicketId")]
    pub issued_ticket_id: Option<String>,
}

impl From<StoredIssuedTicket> for IssuedTicketRecord {
    fn from(t: StoredIssuedTicket) -> Self {
        let label = constraints_display_label(&t.constraints);
        Self {
            id: t.id,
            share_id: t.share_id,
            mode: t.mode,
            ticket: t.ticket,
            status: t.status,
            created_at: t.created_at,
            expires_at: t.expires_at,
            use_count: t.use_count,
            constraints: t.constraints,
            constraints_label: label,
        }
    }
}

impl From<StoredJoinedTicket> for JoinedTicketRecord {
    fn from(t: StoredJoinedTicket) -> Self {
        Self {
            id: t.id,
            share_id: t.share_id,
            ticket: t.ticket,
            joined_at: t.joined_at,
            root_path: t.root_path,
            issued_ticket_id: t.issued_ticket_id,
        }
    }
}

// ── Entitlement records ──────────────────────────────────────────────────────

#[derive(Serialize, Clone, ToSchema)]
pub struct EntitlementRecord {
    #[serde(rename = "entitlementId")]
    pub entitlement_id: String,
    #[serde(rename = "issuedTicketId")]
    pub issued_ticket_id: String,
    #[serde(rename = "granteeNodeId")]
    pub grantee_node_id: Option<String>,
    pub status: TicketStatus,
    #[serde(rename = "maxUses")]
    pub max_uses: u64,
    #[serde(rename = "useCount")]
    pub use_count: u64,
    #[serde(rename = "expiresAt")]
    pub expires_at: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
}

impl From<StoredEntitlement> for EntitlementRecord {
    fn from(e: StoredEntitlement) -> Self {
        Self {
            entitlement_id: e.entitlement_id,
            issued_ticket_id: e.issued_ticket_id,
            grantee_node_id: e.grantee_node_id,
            status: e.status,
            max_uses: e.max_uses,
            use_count: e.use_count,
            expires_at: e.expires_at,
            created_at: e.created_at,
        }
    }
}

// ── Node / mount info ────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct NodeAddrResponse {
    #[serde(rename = "nodeId")]
    pub node_id: String,
    #[serde(rename = "relayUrl")]
    pub relay_url: Option<String>,
    pub addresses: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub struct NodeInfoResponse {
    #[serde(rename = "nodeId")]
    pub node_id: String,
    #[serde(rename = "nodeAddr")]
    pub node_addr: NodeAddrResponse,
    #[serde(rename = "activeWatchers")]
    pub active_watchers: usize,
    #[serde(rename = "whitelistedPeers")]
    pub whitelisted_peers: usize,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: String,
}

#[derive(Serialize, ToSchema, Clone)]
pub struct MountInfoResponse {
    pub source: String,
    pub target: String,
    #[serde(rename = "fsType")]
    pub fs_type: String,
    #[serde(rename = "isReadOnly")]
    pub is_read_only: bool,
}

#[derive(Serialize, ToSchema)]
pub struct TicketResponse {
    pub id: String,
    pub ticket: String,
    pub status: TicketStatus,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: Option<String>,
    #[serde(rename = "useCount")]
    pub use_count: u64,
    pub constraints: TicketConstraints,
    #[serde(rename = "constraintsLabel")]
    pub constraints_label: String,
    pub entitlements: Vec<EntitlementRecord>,
}

// ── Share types ──────────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct Share {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: Option<String>,
    #[serde(rename = "rootPath")]
    pub root_path: Option<String>,
    pub capability: String,
}

// ── Request/input types ──────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
pub struct TicketRevokeInput {
    pub id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct TicketConstraintUpdateInput {
    pub id: String,
    pub constraints: TicketConstraints,
}

#[derive(Deserialize, ToSchema)]
pub struct EntitlementRevokeInput {
    #[serde(rename = "entitlementId")]
    pub entitlement_id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct EntitlementListQuery {
    #[serde(rename = "ticketId")]
    pub ticket_id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ShareCreateInput {
    pub name: String,
    #[serde(rename = "rootPath")]
    pub root_path: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct ShareTicketInput {
    #[serde(rename = "docId")]
    pub doc_id: String,
    pub mode: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: Option<String>,
    pub constraints: Option<TicketConstraints>,
    /// Number of entitlements to create (default 1).
    #[serde(rename = "entitlementCount", default = "default_entitlement_count")]
    pub entitlement_count: u32,
}

fn default_entitlement_count() -> u32 {
    1
}

#[derive(Deserialize, ToSchema)]
pub struct ShareJoinInput {
    pub ticket: String,
    #[serde(rename = "rootPath")]
    pub root_path: Option<String>,
    /// Entitlement ID to claim during join.
    #[serde(rename = "entitlementId")]
    pub entitlement_id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ValidatePathInput {
    pub purpose: String,
    #[serde(rename = "rootPath")]
    pub root_path: String,
}

#[derive(Serialize, ToSchema)]
pub struct ValidatePathResponse {
    pub valid: bool,
    pub reason: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct ShareRemoveInput {
    #[serde(rename = "shareId")]
    pub share_id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ShareSyncProgressQuery {
    #[serde(rename = "shareId")]
    pub share_id: String,
}

#[derive(Serialize, ToSchema)]
pub struct ShareSyncProgressResponse {
    #[serde(rename = "shareId")]
    pub share_id: String,
    pub phase: String,
    #[serde(rename = "processedItems")]
    pub processed_items: u64,
    #[serde(rename = "totalItems")]
    pub total_items: Option<u64>,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    pub message: String,
    #[serde(rename = "isError")]
    pub is_error: bool,
}
