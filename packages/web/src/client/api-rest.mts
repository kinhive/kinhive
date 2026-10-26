import type {
	ActivityEvent,
	BulkConflictResolveInput,
	BulkConflictResolveResponse,
	ConflictResolveInput,
	ConflictResolveResponse,
	DiscoverableEntry,
	InviteCreateInput,
	InviteCreateResponse,
	InviteListItem,
	InviteRedeemInput,
	IssuedTicket,
	JoinedTicket,
	MountInfo,
	NodeInfo,
	OutgoingTrustGrant,
	PeerGrantResponse,
	PeerGrantUpdateInput,
	PeerRevokeInput,
	PeerRevokeResult,
	PeerSession,
	PeerShareRevokeInput,
	Share,
	ShareCreateInput,
	SharePeer,
	ShareRemoveInput,
	SyncConflictRecord,
	SyncProgress,
	TicketConstraintUpdateInput,
	TicketRevokeInput,
	TrustGrantInput,
	TrustGrantResponse,
	TrustRevokeInput,
	TrustRevokeResponse,
} from "./api-contracts.mts";
import { getAdminToken, handleUnauthorized } from "./utils/adminToken.mts";

async function request<T>(path: string, options?: RequestInit): Promise<T> {
	const headers: Record<string, string> = {
		"Content-Type": "application/json",
	};
	const token = getAdminToken();
	if (token) {
		headers.Authorization = `Bearer ${token}`;
	}
	const res = await fetch(`/api/${path}`, {
		...options,
		headers: {
			...headers,
			...(options?.headers as Record<string, string> | undefined),
		},
	});

	if (res.status === 401) {
		handleUnauthorized(token !== null);
		throw new Error("API Error: Unauthorized");
	}

	if (!res.ok) {
		throw new Error(`API Error: ${res.statusText} ${await res.text()}`);
	}

	return res.json() as Promise<T>;
}

export interface ApiRestClient {
	getNodeInfo(): Promise<NodeInfo>;
	listShares(): Promise<Share[]>;
	createShare(input: ShareCreateInput): Promise<Share>;
	redeemInvite(input: InviteRedeemInput): Promise<Share>;
	removeShare(input: ShareRemoveInput): Promise<void>;
	createInvite(input: InviteCreateInput): Promise<InviteCreateResponse>;
	listInvites(spaceId: string): Promise<InviteListItem[]>;
	getShareSyncProgress(shareId: string): Promise<SyncProgress | null>;
	listMounts(): Promise<MountInfo[]>;
	listActivity(): Promise<ActivityEvent[]>;
	listIssuedTickets(): Promise<IssuedTicket[]>;
	listJoinedTickets(): Promise<JoinedTicket[]>;
	revokeTicket(input: TicketRevokeInput): Promise<IssuedTicket>;
	updateTicketConstraints(
		input: TicketConstraintUpdateInput,
	): Promise<IssuedTicket>;
	listPeers(): Promise<PeerSession[]>;
	revokePeer(input: PeerRevokeInput): Promise<PeerRevokeResult>;
	updatePeerGrant(input: PeerGrantUpdateInput): Promise<PeerGrantResponse>;
	revokeSharePeer(input: PeerShareRevokeInput): Promise<PeerRevokeResult>;
	listSharePeers(shareId: string): Promise<SharePeer[]>;
	listShareConflicts(shareId: string): Promise<SyncConflictRecord[]>;
	resolveConflict(
		input: ConflictResolveInput,
	): Promise<ConflictResolveResponse>;
	resolveAllConflicts(
		input: BulkConflictResolveInput,
	): Promise<BulkConflictResolveResponse>;
	// Per-space directional trust (Story 18)
	listTrustGrants(): Promise<OutgoingTrustGrant[]>;
	listDiscoverable(): Promise<DiscoverableEntry[]>;
	grantTrust(input: TrustGrantInput): Promise<TrustGrantResponse>;
	revokeTrust(input: TrustRevokeInput): Promise<TrustRevokeResponse>;
}

export const apiRestClient: ApiRestClient = {
	getNodeInfo: () => request<NodeInfo>("nodeInfo", { method: "GET" }),
	listShares: () => request<Share[]>("sharesList", { method: "GET" }),
	createShare: (input) =>
		request<Share>("shareCreate", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	redeemInvite: (input) =>
		request<Share>("invites/redeem", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	removeShare: async (input) => {
		await request<unknown>("shareRemove", {
			method: "POST",
			body: JSON.stringify(input),
		});
	},
	createInvite: (input) =>
		request<InviteCreateResponse>("invites/create", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listInvites: (spaceId) =>
		request<InviteListItem[]>(
			`invites/list?spaceId=${encodeURIComponent(spaceId)}`,
			{ method: "GET" },
		),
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
	updateTicketConstraints: (input) =>
		request<IssuedTicket>("tickets/constraints", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listPeers: () => request<PeerSession[]>("peers", { method: "GET" }),
	revokePeer: (input) =>
		request<PeerRevokeResult>("peers/revoke", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	updatePeerGrant: (input) =>
		request<PeerGrantResponse>("peers/grant", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	revokeSharePeer: (input) =>
		request<PeerRevokeResult>("peers/revokeShare", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listSharePeers: (shareId) =>
		request<SharePeer[]>(`sharePeers?shareId=${encodeURIComponent(shareId)}`, {
			method: "GET",
		}),
	listShareConflicts: (shareId) =>
		request<SyncConflictRecord[]>(
			`shareConflicts?shareId=${encodeURIComponent(shareId)}`,
			{ method: "GET" },
		),
	resolveConflict: (input) =>
		request<ConflictResolveResponse>("conflicts/resolve", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	resolveAllConflicts: (input) =>
		request<BulkConflictResolveResponse>("conflicts/resolve-all", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listTrustGrants: () =>
		request<OutgoingTrustGrant[]>("trust/grants", { method: "GET" }),
	listDiscoverable: () =>
		request<DiscoverableEntry[]>("trust/discoverable", { method: "GET" }),
	grantTrust: (input) =>
		request<TrustGrantResponse>("trust/grant", {
			method: "POST",
			body: JSON.stringify(input),
		}),
	revokeTrust: (input) =>
		request<TrustRevokeResponse>("trust/grant", {
			method: "DELETE",
			body: JSON.stringify(input),
		}),
};
