import * as z from "zod";
import type {
	ActivityEvent,
	BulkConflictResolveInput,
	BulkConflictResolveResponse,
	ConflictResolveInput,
	ConflictResolveResponse,
	DiscoverableEntry,
	EntitlementRecord,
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
	PeerLabelInput,
	PeerLabelResult,
	PeerRevokeInput,
	PeerRevokeResult,
	PeerSession,
	PeerShareRevokeInput,
	PeerTrustSummary,
	Share,
	ShareCreateInput,
	SharePeer,
	ShareRemoveInput,
	ShareSelection,
	ShareSelectionUpdateInput,
	ShareSelectionUpdateResponse,
	SyncConflictRecord,
	SyncProgress,
	TicketConstraintUpdateInput,
	TicketRevokeInput,
	TrustGrantInput,
	TrustGrantResponse,
	TrustNewSpaceDefaultInput,
	TrustNewSpaceDefaultResponse,
	TrustRevokeInput,
	TrustRevokeResponse,
} from "./api-contracts.mts";
import { schemas } from "./generated/openapi.zod.mts";
import { getAdminToken, handleUnauthorized } from "./utils/adminToken.mts";

const ISSUE_LIMIT = 10;
const EXCERPT_LIMIT = 500;

export class ApiValidationError extends Error {
	readonly endpoint: string;
	readonly issues: readonly string[];
	readonly excerpt: string;

	constructor(endpoint: string, issues: readonly string[], excerpt: string) {
		super(`API Error: invalid response from ${endpoint}: ${issues.join("; ")}`);
		this.name = "ApiValidationError";
		this.endpoint = endpoint;
		this.issues = issues;
		this.excerpt = excerpt;
	}
}

function rejectInvalidResponse(
	endpoint: string,
	issues: readonly string[],
	body: string,
): never {
	const error = new ApiValidationError(
		endpoint,
		issues,
		body.slice(0, EXCERPT_LIMIT),
	);
	console.error(`[api-rest] ${error.message}`);
	throw error;
}

async function sendRequest(
	path: string,
	options?: RequestInit,
): Promise<Response> {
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

	return res;
}

async function parseValidatedResponse<S extends z.ZodType>(
	path: string,
	schema: S,
	res: Response,
): Promise<z.output<S>> {
	if (!res.ok) {
		throw new Error(`API Error: ${res.statusText} ${await res.text()}`);
	}

	const body = await res.text();
	let payload: unknown;
	try {
		payload = JSON.parse(body);
	} catch {
		rejectInvalidResponse(path, ["response body is not valid JSON"], body);
	}

	const parsed = schema.safeParse(payload);
	if (!parsed.success) {
		const issues = parsed.error.issues
			.slice(0, ISSUE_LIMIT)
			.map((issue) => `${issue.path.join(".") || "<root>"}: ${issue.message}`);
		rejectInvalidResponse(path, issues, body);
	}
	return parsed.data;
}

async function request<S extends z.ZodType>(
	path: string,
	schema: S,
	options?: RequestInit,
): Promise<z.output<S>> {
	const res = await sendRequest(path, options);
	return parseValidatedResponse(path, schema, res);
}

async function requestNullable<S extends z.ZodType>(
	path: string,
	schema: S,
	options?: RequestInit,
): Promise<z.output<S> | null> {
	const res = await sendRequest(path, options);
	if (res.status === 404) {
		return null;
	}
	return parseValidatedResponse(path, schema, res);
}

export interface ApiRestClient {
	getNodeInfo(): Promise<NodeInfo>;
	listShares(): Promise<Share[]>;
	createShare(input: ShareCreateInput): Promise<Share>;
	redeemInvite(input: InviteRedeemInput): Promise<Share>;
	removeShare(input: ShareRemoveInput): Promise<void>;
	createInvite(input: InviteCreateInput): Promise<InviteCreateResponse>;
	listInvites(spaceId: string): Promise<InviteListItem[]>;
	revokeEntitlement(entitlementId: string): Promise<EntitlementRecord>;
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
	labelPeer(input: PeerLabelInput): Promise<PeerLabelResult>;
	revokePeer(input: PeerRevokeInput): Promise<PeerRevokeResult>;
	updatePeerGrant(input: PeerGrantUpdateInput): Promise<PeerGrantResponse>;
	revokeSharePeer(input: PeerShareRevokeInput): Promise<PeerRevokeResult>;
	listSharePeers(shareId: string): Promise<SharePeer[]>;
	listShareConflicts(shareId: string): Promise<SyncConflictRecord[]>;
	getShareSelection(shareId: string): Promise<ShareSelection>;
	putShareSelection(
		shareId: string,
		input: ShareSelectionUpdateInput,
	): Promise<ShareSelectionUpdateResponse>;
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
	listTrustPeers(): Promise<PeerTrustSummary[]>;
	setNewSpaceDefault(
		input: TrustNewSpaceDefaultInput,
	): Promise<TrustNewSpaceDefaultResponse>;
}

export const apiRestClient: ApiRestClient = {
	getNodeInfo: () =>
		request("nodeInfo", schemas.NodeInfoResponse, { method: "GET" }),
	listShares: () =>
		request("sharesList", z.array(schemas.Share), { method: "GET" }),
	createShare: (input) =>
		request("shareCreate", schemas.Share, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	redeemInvite: (input) =>
		request("invites/redeem", schemas.Share, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	removeShare: async (input) => {
		await request("shareRemove", z.unknown(), {
			method: "POST",
			body: JSON.stringify(input),
		});
	},
	createInvite: (input) =>
		request("invites/create", schemas.InviteCreateResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listInvites: (spaceId) =>
		request(
			`invites/list?spaceId=${encodeURIComponent(spaceId)}`,
			z.array(schemas.InviteListItem),
			{ method: "GET" },
		),
	revokeEntitlement: (entitlementId) =>
		request("entitlements/revoke", schemas.EntitlementRecord, {
			method: "POST",
			body: JSON.stringify({ entitlementId }),
		}),
	getShareSyncProgress: (shareId) =>
		requestNullable(
			`shareSyncProgress?shareId=${encodeURIComponent(shareId)}`,
			schemas.ShareSyncProgressResponse,
			{ method: "GET" },
		),
	listMounts: () =>
		request("mounts", z.array(schemas.MountInfoResponse), { method: "GET" }),
	listActivity: () =>
		request("activity", z.array(schemas.ActivityEvent), { method: "GET" }),
	listIssuedTickets: () =>
		request("tickets/issued", z.array(schemas.IssuedTicketRecord), {
			method: "GET",
		}),
	listJoinedTickets: () =>
		request("tickets/joined", z.array(schemas.JoinedTicketRecord), {
			method: "GET",
		}),
	revokeTicket: (input) =>
		request("tickets/revoke", schemas.IssuedTicketRecord, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	updateTicketConstraints: (input) =>
		request("tickets/constraints", schemas.IssuedTicketRecord, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listPeers: () =>
		request("peers", z.array(schemas.PeerSessionResponse), { method: "GET" }),
	labelPeer: (input) =>
		request("peers/label", schemas.PeerLabelResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	revokePeer: (input) =>
		request("peers/revoke", schemas.PeerRevokeResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	updatePeerGrant: (input) =>
		request("peers/grant", schemas.PeerGrantResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	revokeSharePeer: (input) =>
		request("peers/revokeShare", schemas.PeerRevokeResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listSharePeers: (shareId) =>
		request(
			`sharePeers?shareId=${encodeURIComponent(shareId)}`,
			z.array(schemas.SharePeerResponse),
			{ method: "GET" },
		),
	listShareConflicts: (shareId) =>
		request(
			`shareConflicts?shareId=${encodeURIComponent(shareId)}`,
			z.array(schemas.SyncConflictRecord),
			{ method: "GET" },
		),
	getShareSelection: (shareId) =>
		request(
			`shares/${encodeURIComponent(shareId)}/selection`,
			schemas.ShareSelectionResponse,
			{ method: "GET" },
		),
	putShareSelection: (shareId, input) =>
		request(
			`shares/${encodeURIComponent(shareId)}/selection`,
			schemas.ShareSelectionUpdateResponse,
			{ method: "PUT", body: JSON.stringify(input) },
		),
	resolveConflict: (input) =>
		request("conflicts/resolve", schemas.ConflictResolveResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	resolveAllConflicts: (input) =>
		request("conflicts/resolve-all", schemas.BulkConflictResolveResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	listTrustGrants: () =>
		request("trust/grants", z.array(schemas.OutgoingTrustGrant), {
			method: "GET",
		}),
	listDiscoverable: () =>
		request("trust/discoverable", z.array(schemas.DiscoverableEntry), {
			method: "GET",
		}),
	grantTrust: (input) =>
		request("trust/grant", schemas.TrustGrantResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
	revokeTrust: (input) =>
		request("trust/grant", schemas.TrustRevokeResponse, {
			method: "DELETE",
			body: JSON.stringify(input),
		}),
	listTrustPeers: () =>
		request("trust/peers", z.array(schemas.PeerTrustSummary), {
			method: "GET",
		}),
	setNewSpaceDefault: (input) =>
		request("trust/new-space-default", schemas.TrustNewSpaceDefaultResponse, {
			method: "POST",
			body: JSON.stringify(input),
		}),
};
