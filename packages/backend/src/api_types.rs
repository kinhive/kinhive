//! HTTP API request/response types shared across handler modules.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::entitlement_store::StoredEntitlement;
use crate::ticket_policy::{TicketConstraints, TicketStatus, constraints_display_label};
use crate::ticket_store::{StoredIssuedTicket, StoredJoinedTicket};

// ── Ticket records ───────────────────────────────────────────────────────────

#[derive(Serialize, Clone, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IssuedTicketRecord {
    pub id: String,
    pub share_id: String,
    pub mode: String,
    pub ticket: String,
    pub status: TicketStatus,
    pub created_at: String,
    pub expires_at: Option<String>,
    pub use_count: u64,
    pub constraints: TicketConstraints,
    pub constraints_label: String,
}

#[derive(Serialize, Clone, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct JoinedTicketRecord {
    pub id: String,
    pub share_id: String,
    pub ticket: String,
    pub joined_at: String,
    pub root_path: Option<String>,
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
#[serde(rename_all = "camelCase")]
pub struct EntitlementRecord {
    pub entitlement_id: String,
    pub issued_ticket_id: String,
    pub grantee_node_id: Option<String>,
    pub status: TicketStatus,
    pub max_uses: u64,
    pub use_count: u64,
    pub expires_at: Option<String>,
    pub created_at: String,
    /// Combined ticket string (`<DocTicket>#<entitlementId>`) that a joiner can
    /// paste directly.  Only populated when the API returns freshly-issued
    /// entitlements — omitted for listings/lookups where the raw ticket is not
    /// available in context.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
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
            ticket: None,
        }
    }
}

// ── Node / mount info ────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NodeAddrResponse {
    pub node_id: String,
    pub relay_url: Option<String>,
    pub addresses: Vec<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NodeInfoResponse {
    pub node_id: String,
    pub node_addr: NodeAddrResponse,
    pub active_watchers: usize,
    pub whitelisted_peers: usize,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: String,
}

#[derive(Serialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MountInfoResponse {
    pub source: String,
    pub target: String,
    pub fs_type: String,
    pub is_read_only: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TicketResponse {
    pub id: String,
    pub ticket: String,
    pub status: TicketStatus,
    pub created_at: String,
    pub expires_at: Option<String>,
    pub use_count: u64,
    pub constraints: TicketConstraints,
    pub constraints_label: String,
    pub entitlements: Vec<EntitlementRecord>,
}

// ── Share types ──────────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub id: String,
    pub name: Option<String>,
    pub created_at: Option<String>,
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
#[serde(rename_all = "camelCase")]
pub struct EntitlementRevokeInput {
    pub entitlement_id: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EntitlementListQuery {
    pub ticket_id: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareCreateInput {
    pub name: String,
    pub root_path: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareTicketInput {
    pub doc_id: String,
    pub mode: String,
    pub expires_at: Option<String>,
    pub constraints: Option<TicketConstraints>,
    /// Number of entitlements to create (default 1).
    #[serde(default = "default_entitlement_count")]
    pub entitlement_count: u32,
}

fn default_entitlement_count() -> u32 {
    1
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareJoinInput {
    /// Combined ticket string in `<DocTicket>#<entitlementId>` format.
    pub ticket: String,
    pub root_path: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ValidatePathInput {
    pub purpose: String,
    pub root_path: String,
}

#[derive(Serialize, ToSchema)]
pub struct ValidatePathResponse {
    pub valid: bool,
    pub reason: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareRemoveInput {
    pub share_id: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareSyncProgressQuery {
    pub share_id: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareSyncProgressResponse {
    pub share_id: String,
    pub phase: String,
    pub processed_items: u64,
    pub total_items: Option<u64>,
    pub updated_at: String,
    pub message: String,
    pub is_error: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareConflictsQuery {
    pub share_id: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictRecord {
    pub share_id: String,
    pub relative_path: String,
    pub kind: String,
    pub details: String,
}

// ── Invite types ─────────────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InviteCreateInput {
    /// The space (share) ID to create an invite for.
    pub space_id: String,
    /// Optional expiry timestamp (RFC 3339).
    pub expires_at: Option<String>,
    /// Optional ticket constraints (defaults apply if omitted).
    pub constraints: Option<TicketConstraints>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InviteCreateResponse {
    /// The compact invite string to share with the joiner.
    pub invite: String,
    /// The entitlement ID embedded in this invite.
    pub entitlement_id: String,
    /// Timestamp when the invite was created.
    pub created_at: String,
    /// Optional expiry timestamp.
    pub expires_at: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InviteListQuery {
    /// The space (share) ID to list invites for.
    pub space_id: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InviteListItem {
    pub entitlement_id: String,
    pub status: String,
    pub created_at: String,
    pub expires_at: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InviteRedeemInput {
    /// The invite string to redeem (starts with `shinv1_`).
    pub invite: String,
    /// Optional root path for synced content.
    pub root_path: Option<String>,
}
