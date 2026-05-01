import type {
	ActivityEvent,
	IssuedTicket,
	JoinedTicket,
	PeerGrantResponse,
	PeerGrantUpdateInput,
	PeerRevokeResult,
	PeerSession,
	PeerShareRevokeInput,
	Share,
	ShareCreateInput,
	ShareJoinInput,
	SharePeer,
	ShareRemoveInput,
	ShareTicketInput,
	ShareTicketOutput,
	TicketRevokeInput,
} from "../api-contracts.ts";
import { apiRestClient } from "../api-rest.ts";
import {
	combineRollbacks,
	invalidateQueryKeys,
	patchMatchingQueriesData,
	patchQueryData,
	type Rollback,
} from "./cacheUtils.ts";
import { apiQueryClient } from "./queryClient.ts";
import { queryKeys } from "./queryKeys.ts";

type MutationName =
	| "createShare"
	| "joinShare"
	| "removeShare"
	| "ticketRevoke"
	| "peerRevoke"
	| "peerShareRevoke"
	| "peerGrantUpdate"
	| "issueShareTicket";

export type MutationMetadata = {
	hints: readonly string[];
	highRisk?: boolean;
	manualOverride?: boolean;
};

export type MutationPolicyMap = Record<
	MutationName,
	{
		metadata: MutationMetadata;
		resolveInvalidateKeys: (ctx: {
			result?: unknown;
			variables: unknown;
		}) => Array<readonly unknown[]>;
	}
>;

export const mutationPolicyMap: MutationPolicyMap = {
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
	joinShare: {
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
	issueShareTicket: {
		metadata: {
			hints: ["tickets.issued", "activity"],
		},
		resolveInvalidateKeys: () => [
			queryKeys.ticketsIssued(),
			queryKeys.activity(),
		],
	},
};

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

function optimisticJoinShare(input: ShareJoinInput): Rollback {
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
		ticket: input.ticket,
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

export function joinShareWithPolicy(input: ShareJoinInput): Promise<Share> {
	return runMutation({
		name: "joinShare",
		variables: input,
		execute: (variables) => apiRestClient.joinShare(variables),
		optimistic: optimisticJoinShare,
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

export function issueShareTicketWithPolicy(
	input: ShareTicketInput,
): Promise<ShareTicketOutput> {
	return runMutation({
		name: "issueShareTicket",
		variables: input,
		execute: (variables) => apiRestClient.issueShareTicket(variables),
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
