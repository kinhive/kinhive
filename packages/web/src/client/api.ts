export interface Share {
	id: string;
	name: string | null;
	createdAt: string | null;
	rootPath: string | null;
	capability: "Read" | "Write";
}

export interface NodeInfo {
	nodeId: string;
	nodeAddr: {
		nodeId: string;
		relayUrl: string | null;
		addresses: string[] | null;
	};
	activeWatchers: number;
}

export interface SyncProgress {
	share_id: string;
	phase: string;
	processed_items: number;
	total_items: number | null;
	message: string;
	is_error: boolean;
}

export interface MountInfo {
	source: string;
	target: string;
	fsType: string;
	isReadOnly: boolean;
}

export type TicketStatus = "pending" | "claimed" | "expired" | "revoked";

export interface IssuedTicket {
	id: string;
	shareId: string;
	mode: "Read" | "Write";
	ticket: string;
	status: TicketStatus;
	createdAt: string;
	expiresAt: string | null;
	oneTime: boolean;
}

export interface JoinedTicket {
	id: string;
	shareId: string;
	ticket: string;
	joinedAt: string;
	rootPath: string | null;
	issuedTicketId: string | null;
}

export type ConnectionPath = "unknown" | "direct" | "relay";
export type PeerSyncState = "idle" | "syncing" | "completed" | "error";
export type TransferDirection =
	| "idle"
	| "upload"
	| "download"
	| "bidirectional";
export type PeerCapability = "Read" | "Write";

export interface PeerSession {
	peerId: string;
	shareCount: number;
	connectionPath: ConnectionPath;
	syncState: PeerSyncState;
	transferDirection: TransferDirection;
}

export interface SharePeer {
	peerId: string;
	capability: PeerCapability;
	connectionPath: ConnectionPath;
	syncState: PeerSyncState;
	transferDirection: TransferDirection;
}

export type ActivityKind =
	| "share_created"
	| "ticket_issued"
	| "ticket_revoked"
	| "share_joined"
	| "peer_revoked";

export interface ActivityEvent {
	id: string;
	kind: ActivityKind;
	message: string;
	createdAt: string;
	shareId: string | null;
	peerId: string | null;
	ticketId: string | null;
}

export interface PeerRevokeResult {
	peerId: string;
	revoked: boolean;
}
