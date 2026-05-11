import type { components } from "./generated/openapi.d.ts";

type Schemas = components["schemas"];

export type TicketStatus = Schemas["TicketStatus"];
export type TicketConstraint = Schemas["TicketConstraint"];
export type TicketConstraintUpdateInput =
	Schemas["TicketConstraintUpdateInput"];

export type ShareCapability = Schemas["ShareCapability"];

export type Share = Omit<
	Schemas["Share"],
	"capability" | "name" | "createdAt" | "rootPath"
> & {
	capability: ShareCapability;
	name: string | null;
	createdAt: string | null;
	rootPath: string | null;
};

export type NodeInfo = Schemas["NodeInfoResponse"];
export type SyncProgress = Schemas["ShareSyncProgressResponse"];
export type MountInfo = Schemas["MountInfoResponse"];
export type ActivityEvent = Schemas["ActivityEvent"];
export type IssuedTicket = Omit<Schemas["IssuedTicketRecord"], "mode"> & {
	mode: "Read" | "Write";
};
export type JoinedTicket = Schemas["JoinedTicketRecord"];
export type PeerSession = Schemas["PeerSessionResponse"];
export type SharePeer = Schemas["SharePeerResponse"];
export type PeerRevokeResult = Schemas["PeerRevokeResponse"];

export type ShareCreateInput = Schemas["ShareCreateInput"];
export type ShareRemoveInput = Schemas["ShareRemoveInput"];
export type InviteCreateInput = Schemas["InviteCreateInput"];
export type InviteCreateResponse = Schemas["InviteCreateResponse"];
export type InviteRedeemInput = Schemas["InviteRedeemInput"];
export type InviteListItem = Schemas["InviteListItem"];
export type TicketRevokeInput = Schemas["TicketRevokeInput"];
export type PeerRevokeInput = Schemas["PeerRevokeInput"];
export type PeerGrantUpdateInput = Schemas["PeerGrantUpdateInput"];
export type PeerGrantResponse = Schemas["PeerGrantResponse"];
export type PeerShareRevokeInput = Schemas["PeerShareRevokeInput"];
export type SyncConflictRecord = Schemas["SyncConflictRecord"];
