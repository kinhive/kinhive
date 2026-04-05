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

async function rpcFetch(endpoint: string, method: string, input?: unknown) {
	const isQuery = method === "GET";
	let url = `/api/${endpoint}`;
	const options: RequestInit = {
		method,
		headers: {
			"Content-Type": "application/json",
		},
	};
	if (!isQuery && input !== undefined) {
		options.body = JSON.stringify(input);
	} else if (isQuery && input !== undefined) {
		const params = new URLSearchParams();
		params.set("input", JSON.stringify(input));
		url += `?${params.toString()}`;
	}
	const res = await fetch(url, options);
	if (!res.ok) {
		throw new Error(`API Error: ${res.statusText} ${await res.text()}`);
	}
	return res.json();
}

export const trpcClient = {
	nodeInfo: { query: () => rpcFetch("nodeInfo", "GET") as Promise<NodeInfo> },
	sharesList: {
		query: () => rpcFetch("sharesList", "GET") as Promise<Share[]>,
	},
	shareCreate: {
		mutate: (input: { name: string; rootPath?: string }) =>
			rpcFetch("shareCreate", "POST", input) as Promise<Share>,
	},
	shareTicket: {
		mutate: (input: {
			docId: string;
			mode: "Read" | "Write";
			expiresAt?: string;
		}) =>
			rpcFetch("shareTicket", "POST", input) as Promise<{
				id: string;
				ticket: string;
				status: TicketStatus;
				createdAt: string;
				expiresAt: string | null;
				oneTime: boolean;
			}>,
	},
	shareJoin: {
		mutate: (input: { ticket: string; rootPath?: string }) =>
			rpcFetch("shareJoin", "POST", input) as Promise<Share>,
	},
	shareRemove: {
		mutate: (input: { shareId: string }) =>
			rpcFetch("shareRemove", "POST", input) as Promise<void>,
	},
	shareSyncProgress: {
		query: (shareId: string) =>
			rpcFetch(
				`shareSyncProgress?shareId=${encodeURIComponent(shareId)}`,
				"GET",
			) as Promise<SyncProgress | null>,
	},
	mountsList: {
		query: () => rpcFetch("mounts", "GET") as Promise<MountInfo[]>,
	},
	activityList: {
		query: () => rpcFetch("activity", "GET") as Promise<ActivityEvent[]>,
	},
	issuedTickets: {
		query: () => rpcFetch("tickets/issued", "GET") as Promise<IssuedTicket[]>,
	},
	joinedTickets: {
		query: () => rpcFetch("tickets/joined", "GET") as Promise<JoinedTicket[]>,
	},
	ticketRevoke: {
		mutate: (input: { id: string }) =>
			rpcFetch("tickets/revoke", "POST", input) as Promise<IssuedTicket>,
	},
	peersList: {
		query: () => rpcFetch("peers", "GET") as Promise<PeerSession[]>,
	},
	peerRevoke: {
		mutate: (input: { peerId: string }) =>
			rpcFetch("peers/revoke", "POST", input) as Promise<PeerRevokeResult>,
	},
	sharePeers: {
		query: (shareId: string) =>
			rpcFetch(
				`sharePeers?shareId=${encodeURIComponent(shareId)}`,
				"GET",
			) as Promise<SharePeer[]>,
	},
};

// Dummy export to satisfy any type imports expecting tRPC backend router shape
export type BackendRouter = unknown;
