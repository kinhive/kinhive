import type { components } from "./generated/openapi.d.ts";

type Schemas = components["schemas"];

export type TicketStatus = Schemas["TicketStatus"];
export type TicketConstraint = Schemas["TicketConstraint"];
export type TicketConstraintUpdateInput =
	Schemas["TicketConstraintUpdateInput"];

export type ShareCapability = Schemas["ShareCapability"];

export type Share = Schemas["Share"];

export type NodeInfo = Schemas["NodeInfoResponse"];
export type SyncProgress = Schemas["ShareSyncProgressResponse"];
export type MountInfo = Schemas["MountInfoResponse"];
export type ActivityEvent = Schemas["ActivityEvent"];
export type IssuedTicket = Schemas["IssuedTicketRecord"];
export type JoinedTicket = Schemas["JoinedTicketRecord"];
export type PeerSession = Schemas["PeerSessionResponse"];
export type SharePeer = Schemas["SharePeerResponse"];
export type PeerRevokeResult = Schemas["PeerRevokeResponse"];
export type PeerLabelInput = Schemas["PeerLabelInput"];
export type PeerLabelResult = Schemas["PeerLabelResponse"];

export type ShareCreateInput = Schemas["ShareCreateInput"];
export type ShareRemoveInput = Schemas["ShareRemoveInput"];
export type InviteCreateInput = Schemas["InviteCreateInput"];
export type InviteCreateResponse = Schemas["InviteCreateResponse"];
export type InviteRedeemInput = Schemas["InviteRedeemInput"];
export type InviteListItem = Schemas["InviteListItem"];
export type EntitlementRecord = Schemas["EntitlementRecord"];
export type TicketRevokeInput = Schemas["TicketRevokeInput"];
export type PeerRevokeInput = Schemas["PeerRevokeInput"];
export type PeerGrantUpdateInput = Schemas["PeerGrantUpdateInput"];
export type PeerGrantResponse = Schemas["PeerGrantResponse"];
export type PeerShareRevokeInput = Schemas["PeerShareRevokeInput"];
export type SyncConflictRecord = Schemas["SyncConflictRecord"];
export type ConflictResolveInput = Schemas["ConflictResolveInput"];
export type ConflictResolveResponse = Schemas["ConflictResolveResponse"];
export type BulkConflictResolveInput = Schemas["BulkConflictResolveInput"];
export type BulkConflictResolveResponse =
	Schemas["BulkConflictResolveResponse"];

// ── Download selection (Story 436) ────────────────────────────────────────────────

export type ManifestPathRecord = Schemas["ManifestPathRecord"];
export type SelectionRuleRecord = Schemas["SelectionRuleRecord"];
export type ShareSelection = Schemas["ShareSelectionResponse"];
export type ShareSelectionUpdateInput = Schemas["ShareSelectionUpdateInput"];
export type ShareSelectionUpdateResponse =
	Schemas["ShareSelectionUpdateResponse"];

// ── Per-space directional trust (Story 18) ─────────────────────────────────────────

export type TrustCaps = Schemas["TrustCaps"];
export type TrustGrantInput = Schemas["TrustGrantInput"];
export type TrustGrantResponse = Schemas["TrustGrantResponse"];
export type TrustRevokeInput = Schemas["TrustRevokeInput"];
export type TrustRevokeResponse = Schemas["TrustRevokeResponse"];
export type OutgoingTrustGrant = Schemas["OutgoingTrustGrant"];
export type DiscoverableEntry = Schemas["DiscoverableEntry"];
export type PeerTrustEdge = Schemas["PeerTrustEdge"];
export type PeerTrustSummary = Schemas["PeerTrustSummary"];
export type TrustNewSpaceDefaultInput = Schemas["TrustNewSpaceDefaultInput"];
export type TrustNewSpaceDefaultResponse =
	Schemas["TrustNewSpaceDefaultResponse"];
