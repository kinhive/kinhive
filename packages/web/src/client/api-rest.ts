import type {
	ActivityEvent,
	IssuedTicket,
	JoinedTicket,
	MountInfo,
	NodeInfo,
	PeerRevokeResult,
	PeerSession,
	Share,
	SharePeer,
	SyncProgress,
	TicketStatus,
} from "./api.ts";

async function request<T>(path: string, options?: RequestInit): Promise<T> {
	const res = await fetch(`/api/${path}`, {
		headers: {
			"Content-Type": "application/json",
		},
		...options,
	});

	if (!res.ok) {
		throw new Error(`API Error: ${res.statusText} ${await res.text()}`);
	}

	return res.json() as Promise<T>;
}

export interface ShareCreateInput {
	name: string;
	rootPath?: string;
}

export interface ShareJoinInput {
	ticket: string;
	rootPath?: string;
}

export interface ShareTicketInput {
	docId: string;
	mode: "Read" | "Write";
	expiresAt?: string;
}

export interface ShareTicketOutput {
	id: string;
	ticket: string;
	status: TicketStatus;
	createdAt: string;
	expiresAt: string | null;
	oneTime: boolean;
}

export interface ApiRestClient {
	getNodeInfo(): Promise<NodeInfo>;
	listShares(): Promise<Share[]>;
	createShare(input: ShareCreateInput): Promise<Share>;
	joinShare(input: ShareJoinInput): Promise<Share>;
	removeShare(input: { shareId: string }): Promise<void>;
	issueShareTicket(input: ShareTicketInput): Promise<ShareTicketOutput>;
	getShareSyncProgress(shareId: string): Promise<SyncProgress | null>;
	listMounts(): Promise<MountInfo[]>;
	listActivity(): Promise<ActivityEvent[]>;
	listIssuedTickets(): Promise<IssuedTicket[]>;
	listJoinedTickets(): Promise<JoinedTicket[]>;
	revokeTicket(input: { id: string }): Promise<IssuedTicket>;
	listPeers(): Promise<PeerSession[]>;
	revokePeer(input: { peerId: string }): Promise<PeerRevokeResult>;
	listSharePeers(shareId: string): Promise<SharePeer[]>;
}

export const apiRestClient: ApiRestClient = {
	getNodeInfo: () => request<NodeInfo>("nodeInfo", { method: "GET" }),
	listShares: () => request<Share[]>("sharesList", { method: "GET" }),
	createShare: (input) =>
		request<Share>("shareCreate", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	joinShare: (input) =>
		request<Share>("shareJoin", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	removeShare: async (input) => {
		await request<unknown>("shareRemove", {
			method: "POST",
			body: JSON.stringify(input),
		});
	},
	issueShareTicket: (input) =>
		request<ShareTicketOutput>("shareTicket", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	getShareSyncProgress: (shareId) =>
		request<SyncProgress | null>(
			`shareSyncProgress?shareId=${encodeURIComponent(shareId)}`,
			{ method: "GET" },
		),
	listMounts: () => request<MountInfo[]>("mounts", { method: "GET" }),
	listActivity: () => request<ActivityEvent[]>("activity", { method: "GET" }),
	listIssuedTickets: () =>
		request<IssuedTicket[]>("tickets/issued", { method: "GET" }),
	listJoinedTickets: () =>
		request<JoinedTicket[]>("tickets/joined", { method: "GET" }),
	revokeTicket: (input) =>
		request<IssuedTicket>("tickets/revoke", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listPeers: () => request<PeerSession[]>("peers", { method: "GET" }),
	revokePeer: (input) =>
		request<PeerRevokeResult>("peers/revoke", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listSharePeers: (shareId) =>
		request<SharePeer[]>(`sharePeers?shareId=${encodeURIComponent(shareId)}`, {
			method: "GET",
		}),
};
