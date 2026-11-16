import type {
	ActivityEvent,
	BulkConflictResolveInput,
	ConflictResolveInput,
	DiscoverableEntry,
	EntitlementRecord,
	InviteCreateInput,
	InviteCreateResponse,
	InviteRedeemInput,
	IssuedTicket,
	JoinedTicket,
	OutgoingTrustGrant,
	PeerGrantResponse,
	PeerGrantUpdateInput,
	PeerLabelInput,
	PeerLabelResult,
	PeerRevokeResult,
	PeerSession,
	PeerShareRevokeInput,
	Share,
	ShareCreateInput,
	SharePeer,
	ShareRemoveInput,
	TicketRevokeInput,
	TrustGrantInput,
	TrustGrantResponse,
	TrustNewSpaceDefaultInput,
	TrustRevokeInput,
	TrustRevokeResponse,
} from "../api-contracts.mts";
import { apiRestClient } from "../api-rest.mts";
import {
	combineRollbacks,
	invalidateQueryKeys,
	patchMatchingQueriesData,
	patchQueryData,
	type Rollback,
} from "./cacheUtils.mts";
import { apiQueryClient } from "./queryClient.mts";
import { queryKeys } from "./queryKeys.mts";

export type MutationMetadata = {
	hints: readonly string[];
	highRisk?: boolean;
	manualOverride?: boolean;
};

type MutationPolicyEntry = {
	metadata: MutationMetadata;
	resolveInvalidateKeys: (ctx: {
		result?: unknown;
		variables: unknown;
	}) => Array<readonly unknown[]>;
};

export const mutationPolicyMap = {
	createShare: {
		metadata: {
			hints: ["shares", "activity", "tickets", "peers"],
			manualOverride: true,
		},
		resolveInvalidateKeys: ({ result }) => {
			const created = result as Share | undefined;
			return [
				queryKeys.shares(),
				queryKeys.activity(),
				queryKeys.ticketsIssued(),
				queryKeys.ticketsJoined(),
				queryKeys.peers(),
				queryKeys.trustPeers(),
				queryKeys.trustGrants(),
				...(created?.id
					? [
							queryKeys.shareDetail(created.id),
							queryKeys.sharePeers(created.id),
							queryKeys.shareSyncProgress(created.id),
						]
					: []),
			];
		},
	},
	redeemInvite: {
		metadata: {
			hints: ["shares", "tickets.joined", "activity", "peers"],
			highRisk: true,
			manualOverride: true,
		},
		resolveInvalidateKeys: ({ result }) => {
			const joined = result as Share | undefined;
			return [
				queryKeys.shares(),
				queryKeys.ticketsJoined(),
				queryKeys.activity(),
				queryKeys.peers(),
				...(joined?.id
					? [
							queryKeys.shareDetail(joined.id),
							queryKeys.sharePeers(joined.id),
							queryKeys.shareSyncProgress(joined.id),
						]
					: []),
			];
		},
	},
	removeShare: {
		metadata: {
			hints: ["shares", "tickets", "activity", "peers", "share.detail"],
			highRisk: true,
			manualOverride: true,
		},
		resolveInvalidateKeys: ({ variables }) => {
			const input = variables as ShareRemoveInput;
			return [
				queryKeys.shares(),
				queryKeys.ticketsIssued(),
				queryKeys.ticketsJoined(),
				queryKeys.activity(),
				queryKeys.peers(),
				queryKeys.shareDetail(input.shareId),
				queryKeys.sharePeers(input.shareId),
				queryKeys.shareSyncProgress(input.shareId),
			];
		},
	},
	ticketRevoke: {
		metadata: {
			hints: ["tickets.issued", "activity"],
			manualOverride: false,
		},
		resolveInvalidateKeys: () => [
			queryKeys.ticketsIssued(),
			queryKeys.activity(),
		],
	},
	entitlementRevoke: {
		metadata: {
			hints: ["peers", "activity", "shares", "tickets.issued"],
			highRisk: true,
		},
		resolveInvalidateKeys: () => [
			queryKeys.peers(),
			queryKeys.activity(),
			queryKeys.shares(),
			["shares", "peers"],
			queryKeys.ticketsIssued(),
		],
	},
	peerRevoke: {
		metadata: {
			hints: ["peers", "activity", "shares"],
			highRisk: true,
			manualOverride: true,
		},
		resolveInvalidateKeys: () => [
			queryKeys.peers(),
			queryKeys.activity(),
			queryKeys.shares(),
			["shares", "peers"],
		],
	},
	peerShareRevoke: {
		metadata: {
			hints: ["peers", "activity", "shares"],
			highRisk: false,
			manualOverride: false,
		},
		resolveInvalidateKeys: ({ variables }) => {
			const input = variables as PeerShareRevokeInput;
			return [
				queryKeys.peers(),
				queryKeys.activity(),
				queryKeys.sharePeers(input.shareId),
			];
		},
	},
	peerGrantUpdate: {
		metadata: {
			hints: ["peers", "shares"],
			highRisk: false,
			manualOverride: false,
		},
		resolveInvalidateKeys: ({ variables }) => {
			const input = variables as PeerGrantUpdateInput;
			return [queryKeys.peers(), queryKeys.sharePeers(input.shareId)];
		},
	},
	peerLabel: {
		metadata: {
			hints: ["peers"],
			highRisk: false,
			manualOverride: false,
		},
		resolveInvalidateKeys: () => [queryKeys.peers(), ["shares", "peers"]],
	},
	trustGrant: {
		metadata: {
			hints: ["trust.grants", "trust.discoverable"],
			highRisk: false,
			manualOverride: false,
		},
		resolveInvalidateKeys: () => [
			queryKeys.trustGrants(),
			queryKeys.trustDiscoverable(),
			queryKeys.trustPeers(),
		],
	},
	trustRevoke: {
		metadata: {
			hints: ["trust.grants", "trust.discoverable"],
			highRisk: true,
			manualOverride: false,
		},
		resolveInvalidateKeys: () => [
			queryKeys.trustGrants(),
			queryKeys.trustDiscoverable(),
			queryKeys.trustPeers(),
		],
	},
	trustNewSpaceDefault: {
		metadata: {
			hints: ["trust.peers"],
			highRisk: false,
			manualOverride: false,
		},
		resolveInvalidateKeys: () => [
			queryKeys.trustPeers(),
			queryKeys.trustGrants(),
		],
	},
	createInvite: {
		metadata: {
			hints: ["tickets.issued", "activity"],
		},
		resolveInvalidateKeys: () => [
			queryKeys.ticketsIssued(),
			queryKeys.activity(),
		],
	},
	resolveConflict: {
		metadata: {
			hints: ["conflicts", "activity"],
		},
		resolveInvalidateKeys: ({ variables }) => {
			const input = variables as ConflictResolveInput;
			return [queryKeys.shareConflicts(input.shareId), queryKeys.activity()];
		},
	},
	resolveAllConflicts: {
		metadata: {
			hints: ["conflicts", "activity"],
		},
		resolveInvalidateKeys: ({ variables }) => {
			const input = variables as BulkConflictResolveInput;
			return [queryKeys.shareConflicts(input.shareId), queryKeys.activity()];
		},
	},
} satisfies Record<string, MutationPolicyEntry>;

export type MutationName = keyof typeof mutationPolicyMap;
export type MutationPolicyMap = typeof mutationPolicyMap;

function optimisticCreateShare(input: ShareCreateInput): Rollback {
	const optimisticShare: Share = {
		id: `optimistic:create:${Date.now()}`,
		name: input.name,
		capability: "Write",
		createdAt: new Date().toISOString(),
		rootPath: input.rootPath ?? null,
	};
	return patchQueryData<Share[]>(queryKeys.shares(), (prev = []) => [
		...prev,
		optimisticShare,
	]);
}

function optimisticRedeemInvite(input: InviteRedeemInput): Rollback {
	const optimisticShare: Share = {
		id: `optimistic:join:${Date.now()}`,
		name: "Joining share...",
		capability: "Read",
		createdAt: new Date().toISOString(),
		rootPath: input.rootPath ?? null,
	};
	const rollbackShares = patchQueryData<Share[]>(
		queryKeys.shares(),
		(prev = []) => [...prev, optimisticShare],
	);

	const optimisticJoinedTicket: JoinedTicket = {
		id: `optimistic:ticket:${Date.now()}`,
		ticket: input.invite,
		shareId: optimisticShare.id,
		joinedAt: new Date().toISOString(),
		rootPath: input.rootPath ?? null,
		issuedTicketId: null,
	};
	const rollbackJoinedTickets = patchQueryData<JoinedTicket[]>(
		queryKeys.ticketsJoined(),
		(prev = []) => [optimisticJoinedTicket, ...prev],
	);

	return combineRollbacks(rollbackJoinedTickets, rollbackShares);
}

function optimisticRemoveShare(input: ShareRemoveInput): Rollback {
	return patchQueryData<Share[]>(queryKeys.shares(), (prev = []) =>
		prev.filter((share) => share.id !== input.shareId),
	);
}

function optimisticRevokeTicket(input: TicketRevokeInput): Rollback {
	return patchQueryData<IssuedTicket[]>(
		queryKeys.ticketsIssued(),
		(prev = []) =>
			prev.map((ticket) =>
				ticket.id === input.id ? { ...ticket, status: "revoked" } : ticket,
			),
	);
}

function optimisticRevokePeer(peerId: string): Rollback {
	const rollbackPeerList = patchQueryData<PeerSession[]>(
		queryKeys.peers(),
		(prev = []) => prev.filter((peer) => peer.peerId !== peerId),
	);
	const rollbackSharePeers = patchMatchingQueriesData<SharePeer[]>(
		["shares", "peers"],
		(prev = []) => prev.filter((peer) => peer.peerId !== peerId),
	);
	return combineRollbacks(rollbackSharePeers, rollbackPeerList);
}

async function runMutation<TInput, TResult>(args: {
	name: MutationName;
	variables: TInput;
	execute: (input: TInput) => Promise<TResult>;
	optimistic?: (variables: TInput) => Rollback;
}): Promise<TResult> {
	const policy = mutationPolicyMap[args.name];
	const rollback = args.optimistic?.(args.variables);
	try {
		const result = await args.execute(args.variables);
		await invalidateQueryKeys(
			policy.resolveInvalidateKeys({ variables: args.variables, result }),
			apiQueryClient,
		);
		return result;
	} catch (error) {
		rollback?.();
		throw error;
	}
}

export function createShareWithPolicy(input: ShareCreateInput): Promise<Share> {
	return runMutation({
		name: "createShare",
		variables: input,
		execute: (variables) => apiRestClient.createShare(variables),
		optimistic: optimisticCreateShare,
	});
}

export function redeemInviteWithPolicy(
	input: InviteRedeemInput,
): Promise<Share> {
	return runMutation({
		name: "redeemInvite",
		variables: input,
		execute: (variables) => apiRestClient.redeemInvite(variables),
		optimistic: optimisticRedeemInvite,
	});
}

export function removeShareWithPolicy(input: ShareRemoveInput): Promise<void> {
	return runMutation({
		name: "removeShare",
		variables: input,
		execute: (variables) => apiRestClient.removeShare(variables),
		optimistic: optimisticRemoveShare,
	});
}

export function revokeTicketWithPolicy(
	input: TicketRevokeInput,
): Promise<IssuedTicket> {
	return runMutation({
		name: "ticketRevoke",
		variables: input,
		execute: (variables) => apiRestClient.revokeTicket(variables),
		optimistic: optimisticRevokeTicket,
	});
}

export function revokeEntitlementWithPolicy(
	entitlementId: string,
): Promise<EntitlementRecord> {
	return runMutation({
		name: "entitlementRevoke",
		variables: entitlementId,
		execute: (variables) => apiRestClient.revokeEntitlement(variables),
	});
}

export function revokePeerWithPolicy(
	peerId: string,
): Promise<PeerRevokeResult> {
	return runMutation({
		name: "peerRevoke",
		variables: peerId,
		execute: (variables) => apiRestClient.revokePeer({ peerId: variables }),
		optimistic: optimisticRevokePeer,
	});
}

export function labelPeerWithPolicy(
	input: PeerLabelInput,
): Promise<PeerLabelResult> {
	return runMutation({
		name: "peerLabel",
		variables: input,
		execute: (variables) => apiRestClient.labelPeer(variables),
	});
}

export function revokeSharePeerWithPolicy(
	input: PeerShareRevokeInput,
): Promise<PeerRevokeResult> {
	return runMutation({
		name: "peerShareRevoke",
		variables: input,
		execute: (variables) => apiRestClient.revokeSharePeer(variables),
	});
}

export function updatePeerGrantWithPolicy(
	input: PeerGrantUpdateInput,
): Promise<PeerGrantResponse> {
	return runMutation({
		name: "peerGrantUpdate",
		variables: input,
		execute: (variables) => apiRestClient.updatePeerGrant(variables),
	});
}

export function createInviteWithPolicy(
	input: InviteCreateInput,
): Promise<InviteCreateResponse> {
	return runMutation({
		name: "createInvite",
		variables: input,
		execute: (variables) => apiRestClient.createInvite(variables),
	});
}

export function resolveConflictWithPolicy(
	input: ConflictResolveInput,
): Promise<import("../api-contracts.mts").ConflictResolveResponse> {
	return runMutation({
		name: "resolveConflict",
		variables: input,
		execute: (variables) => apiRestClient.resolveConflict(variables),
	});
}

export function resolveAllConflictsWithPolicy(
	input: BulkConflictResolveInput,
): Promise<import("../api-contracts.mts").BulkConflictResolveResponse> {
	return runMutation({
		name: "resolveAllConflicts",
		variables: input,
		execute: (variables) => apiRestClient.resolveAllConflicts(variables),
	});
}

export function resolveMutationMetadata(
	mutation: MutationName,
): MutationMetadata {
	return mutationPolicyMap[mutation].metadata;
}

export function activityPatch(
	events: ActivityEvent[],
	entry: ActivityEvent,
): ActivityEvent[] {
	return [entry, ...events].slice(0, 50);
}

export function listTrustGrantsCached(): Promise<OutgoingTrustGrant[]> {
	return apiQueryClient.fetchQuery({
		queryKey: [...queryKeys.trustGrants()],
		queryFn: apiRestClient.listTrustGrants,
		staleTime: 5_000,
	});
}

export function listPeerTrustCached(): Promise<
	import("../api-contracts.mts").PeerTrustSummary[]
> {
	return apiQueryClient.fetchQuery({
		queryKey: [...queryKeys.trustPeers()],
		queryFn: apiRestClient.listTrustPeers,
		staleTime: 5_000,
	});
}

export function listDiscoverableCached(): Promise<DiscoverableEntry[]> {
	return apiQueryClient.fetchQuery({
		queryKey: [...queryKeys.trustDiscoverable()],
		queryFn: apiRestClient.listDiscoverable,
		staleTime: 5_000,
	});
}

export function grantTrustWithPolicy(
	input: TrustGrantInput,
): Promise<TrustGrantResponse> {
	return runMutation({
		name: "trustGrant",
		variables: input,
		execute: (variables) => apiRestClient.grantTrust(variables),
	});
}

export function revokeTrustWithPolicy(
	input: TrustRevokeInput,
): Promise<TrustRevokeResponse> {
	return runMutation({
		name: "trustRevoke",
		variables: input,
		execute: (variables) => apiRestClient.revokeTrust(variables),
	});
}

export function setNewSpaceDefaultWithPolicy(
	input: TrustNewSpaceDefaultInput,
): Promise<import("../api-contracts.mts").TrustNewSpaceDefaultResponse> {
	return runMutation({
		name: "trustNewSpaceDefault",
		variables: input,
		execute: (variables) => apiRestClient.setNewSpaceDefault(variables),
	});
}
