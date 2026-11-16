//! HTTP API request/response types shared across handler modules.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::entitlement_store::StoredEntitlement;
use crate::handlers::peer_api::ShareCapability;
use crate::mirror_state::ConflictKind;
use crate::ticket_policy::{TicketConstraints, TicketStatus, constraints_display_label};
use crate::ticket_store::{StoredIssuedTicket, StoredJoinedTicket};

// ── Shared enums ─────────────────────────────────────────────────────────────

/// Resolution strategy for a sync conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConflictResolveStrategy {
    KeepLocal,
    KeepRemote,
    KeepBoth,
}

/// Sync phase for read-mirror synchronization progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SyncPhase {
    Queued,
    DiscoveringLocalState,
    FetchingManifest,
    ApplyingPlan,
    Completed,
    Error,
}

impl SyncPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            SyncPhase::Queued => "queued",
            SyncPhase::DiscoveringLocalState => "discovering-local-state",
            SyncPhase::FetchingManifest => "fetching-manifest",
            SyncPhase::ApplyingPlan => "applying-plan",
            SyncPhase::Completed => "completed",
            SyncPhase::Error => "error",
        }
    }
}

/// Purpose for root-path validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PathPurpose {
    Source,
    Target,
}

// ── Ticket records ───────────────────────────────────────────────────────────

#[derive(Serialize, Clone, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IssuedTicketRecord {
    pub id: String,
    pub share_id: String,
    pub mode: ShareCapability,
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
        let mode = match t.mode.as_str() {
            "Write" => ShareCapability::Write,
            _ => ShareCapability::Read,
        };
        Self {
            id: t.id,
            share_id: t.share_id,
            mode,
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
    pub build: BuildStampResponse,
}

/// Build identity of the running binary.
///
/// `commit` is the full 40-character SHA the image was built from, or the
/// literal `dev` for a build compiled without `KINHIVE_BUILD_SHA`.
#[derive(Serialize, ToSchema, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BuildStampResponse {
    pub version: String,
    pub commit: String,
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
    pub is_directory: bool,
}

// ── Share types ──────────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub id: String,
    pub name: Option<String>,
    pub created_at: Option<String>,
    pub root_path: Option<String>,
    pub capability: ShareCapability,
    /// Peers that received an edge for this Space from their creation-time default.
    /// Present only on the create response; a listing does not report it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_granted_peers: Option<Vec<String>>,
}

impl From<&crate::domain::space::Space> for Share {
    fn from(space: &crate::domain::space::Space) -> Self {
        Self {
            id: space.id.to_string(),
            name: space.name.clone(),
            created_at: space.created_at.clone(),
            root_path: space
                .root_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            capability: match space.capability {
                crate::domain::space::SpaceCapability::Write => ShareCapability::Write,
                crate::domain::space::SpaceCapability::Read => ShareCapability::Read,
            },
            auto_granted_peers: None,
        }
    }
}

impl From<crate::domain::space::Space> for Share {
    fn from(space: crate::domain::space::Space) -> Self {
        Self::from(&space)
    }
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
pub struct ValidatePathInput {
    pub purpose: PathPurpose,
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
    /// Also delete the files a joined Space materialized. The Space's own
    /// storage is released either way; an owned Space's source directory is
    /// never touched.
    #[serde(default)]
    pub purge: bool,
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
    pub phase: SyncPhase,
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

/// One shared path this node holds metadata for and has not downloaded,
/// because the local `.kinhive-select` excludes it.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AvailableEntryRecord {
    pub share_id: String,
    /// Share-relative path, exactly as published.
    pub relative_path: String,
    /// Content hash of the version the owner published.
    pub content_hash: Option<String>,
    /// Document revision of that version.
    pub last_seen_revision: Option<String>,
}

/// One mirrored path the user removed from disk while keeping it selected.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FreedEntryRecord {
    pub share_id: String,
    /// Share-relative path, exactly as published.
    pub relative_path: String,
    /// Content hash of the version the owner published.
    pub content_hash: Option<String>,
    /// Document revision of that version.
    pub last_seen_revision: Option<String>,
}

/// The path a free or restore call acts on.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareFreePathInput {
    pub share_id: String,
    /// Share-relative path, in the Space's `/`-separated wire form.
    pub relative_path: String,
}

/// What a free call did: the disk it reclaimed and where the content went.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareFreePathResponse {
    pub share_id: String,
    pub relative_path: String,
    /// Bytes removed from the mirror root by this call; zero when the file was
    /// already gone or the path was already freed.
    pub freed_bytes: u64,
    /// Whether this node's blob store still holds the content in full.
    pub blob_retained: bool,
    /// The path's projection kind after the call.
    pub path_kind: String,
    /// What the call did, worded as a per-node consequence of serving being off
    /// by default rather than as a protocol guarantee.
    pub note: String,
}

/// What a restore call did: the disk it wrote back and whether it needed a peer.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareRestorePathResponse {
    pub share_id: String,
    pub relative_path: String,
    /// Bytes written into the mirror root by this call.
    pub restored_bytes: u64,
    /// Whether a provider had to be contacted for the content.
    pub fetched_from_network: bool,
    /// The path's projection kind after the call.
    pub path_kind: String,
}

/// One parsed rule of a selection file, with what it currently matches.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SelectionRuleRecord {
    /// `include` for a `+` rule, `exclude` for a `-` rule.
    pub effect: String,
    /// The rule as written, without its `+`/`-` prefix.
    pub pattern: String,
    /// Manifest paths this rule matches.
    pub matched_paths: usize,
    /// Whether a later rule overrides this one for at least one matched path.
    pub overridden: bool,
}

/// One path of a Space's manifest, with the local copy this node holds and
/// whether the effective download selection includes it.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManifestPathRecord {
    /// Share-relative path, exactly as published.
    pub relative_path: String,
    /// `mirrored` (a local file), `available` (metadata only) or `freed`
    /// (removed from disk while staying selected).
    pub kind: String,
    /// Whether the effective selection downloads this path.
    pub selected: bool,
    /// How the effective selection treats the path: `whole` (a directory rule
    /// covers it, so later files land too), `file` (a rule names it exactly),
    /// `excluded` (a `-` rule carves it out), `none` (no rule matches) or
    /// `unfiltered` (no selection file at all, so everything downloads).
    pub state: String,
    /// The rule that decided the state, written with its `+`/`-` prefix.
    pub rule: Option<String>,
    /// Whether `rule` named an ancestor directory rather than this path, so the
    /// path carries no rule of its own.
    pub inherited: bool,
    /// Size the owner published, when the manifest carries one.
    pub size_bytes: Option<u64>,
}

/// The effective download selection of one share: the file as stored and what
/// each rule currently does.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareSelectionResponse {
    pub share_id: String,
    /// The file text exactly as stored; empty when there is no file.
    pub text: String,
    /// Parsed rules, one row per `+`/`-` line in file order.
    pub rules: Vec<SelectionRuleRecord>,
    /// Manifest paths the selection keeps off disk.
    pub excluded_paths: usize,
    /// Manifest paths the selection downloads.
    pub selected_paths: usize,
    /// One row per manifest path, for the selection tree.
    pub manifest: Vec<ManifestPathRecord>,
    /// Set when the stored file does not parse; the selection then downloads
    /// nothing until it is fixed.
    pub error: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareSelectionUpdateInput {
    /// The complete selection text, written verbatim after validation.
    pub text: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareSelectionUpdateResponse {
    pub selection: ShareSelectionResponse,
    /// Paths the new selection starts downloading on the next cycle.
    pub newly_selected: Vec<String>,
    /// Paths the new selection stops downloading. Nothing is deleted: these
    /// keep their files and their metadata until a later cycle frees them.
    pub newly_deselected: Vec<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictRecord {
    pub share_id: String,
    pub relative_path: String,
    pub kind: ConflictKind,
    pub details: String,
    /// When the conflict was first recorded (RFC 3339).
    pub created_at: String,
    /// When the conflict row last changed (RFC 3339).
    pub updated_at: String,
}

/// One row of a share's cross-OS compatibility list: a wire path that
/// materialized under a local alias (or not at all) and why (Story 71).
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompatEntryRecord {
    pub share_id: String,
    /// Original wire name, exactly as published.
    pub wire_path: String,
    /// The on-disk name without the reserved alias marker; absent when the
    /// entry could not be materialized at all.
    pub local_path: Option<String>,
    pub reason: crate::sync::NameMappingReason,
    pub not_materialized: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConflictResolveInput {
    pub share_id: String,
    pub relative_path: String,
    pub kind: ConflictKind,
    pub strategy: ConflictResolveStrategy,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConflictResolveResponse {
    pub resolved: bool,
    pub message: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BulkConflictResolveInput {
    pub share_id: String,
    pub strategy: ConflictResolveStrategy,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BulkConflictResolveResponse {
    pub resolved_count: usize,
    pub failed_count: usize,
    pub message: String,
}

// ── Invite types ─────────────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InviteCreateInput {
    /// The space (share) ID to create an invite for.
    pub space_id: String,
    /// Lifetime of the invite link in seconds, counted from creation.
    #[schema(required = true, nullable = false, minimum = 1)]
    pub link_ttl_secs: Option<i64>,
    /// Optional expiry timestamp (RFC 3339) of the access this invite grants.
    pub expires_at: Option<String>,
    /// Optional ticket constraints (defaults apply if omitted).
    pub constraints: Option<TicketConstraints>,
    /// Edge capability this invite offers its joiner: `Read` (default) or
    /// `Write`. The transport ticket stays Read-mode either way.
    pub edge_capability: Option<String>,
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
    /// Optional expiry timestamp of the access the invite grants.
    pub expires_at: Option<String>,
    /// Deadline for redeeming this invite.
    pub link_expires_at: String,
    /// Edge capability this invite offers its joiner.
    pub edge_capability: crate::domain::edge_reducer::EdgeCapability,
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
    pub status: TicketStatus,
    /// When this invite's entitlement was created (its own event time), not the
    /// ticket's.
    pub created_at: String,
    /// Expiry of the access this invite granted.
    pub expires_at: Option<String>,
    /// Deadline for redeeming this invite.
    pub link_expires_at: Option<String>,
    /// Whether the invite has been redeemed. A bound invite that still allows
    /// more uses reads `pending`, so callers need this to tell it from an
    /// unclaimed one.
    pub bound: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InviteRedeemInput {
    /// The invite string to redeem (starts with `kinhive1_`).
    pub invite: String,
    /// Optional root path for synced content.
    pub root_path: Option<String>,
}
