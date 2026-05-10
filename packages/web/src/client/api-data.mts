import type {
	ActivityEvent,
	IssuedTicket,
	JoinedTicket,
	MountInfo,
	NodeInfo,
	PeerGrantUpdateInput,
	PeerSession,
	Share,
	ShareCreateInput,
	ShareJoinInput,
	ShareRemoveInput,
	ShareTicketInput,
	ShareTicketOutput,
	SyncConflictRecord,
	SyncProgress,
	TicketRevokeInput,
} from "./api-contracts.mts";
import { apiRestClient } from "./api-rest.mts";
import {
	createShareWithPolicy,
	issueShareTicketWithPolicy,
	joinShareWithPolicy,
	removeShareWithPolicy,
	revokePeerWithPolicy,
	revokeSharePeerWithPolicy,
	revokeTicketWithPolicy,
	updatePeerGrantWithPolicy,
} from "./cache/mutationPolicies.mts";
import { apiQueryClient } from "./cache/queryClient.mts";
import { queryKeys } from "./cache/queryKeys.mts";

async function fetchCached<T>(
	queryKey: readonly unknown[],
	queryFn: () => Promise<T>,
	staleTime = 5_000,
): Promise<T> {
	return apiQueryClient.fetchQuery({
		queryKey: [...queryKey],
		queryFn,
		staleTime,
	});
}

export const apiDataClient = {
	listShares: () =>
		fetchCached<Share[]>(queryKeys.shares(), apiRestClient.listShares),
	getNodeInfo: () =>
		fetchCached<NodeInfo>(queryKeys.nodeInfo(), apiRestClient.getNodeInfo),
	listMounts: () =>
		fetchCached<MountInfo[]>(
			queryKeys.mounts(),
			apiRestClient.listMounts,
			30_000,
		),
	listActivity: () =>
		fetchCached<ActivityEvent[]>(
			queryKeys.activity(),
			apiRestClient.listActivity,
		),
	listIssuedTickets: () =>
		fetchCached<IssuedTicket[]>(
			queryKeys.ticketsIssued(),
			apiRestClient.listIssuedTickets,
		),
	listJoinedTickets: () =>
		fetchCached<JoinedTicket[]>(
			queryKeys.ticketsJoined(),
			apiRestClient.listJoinedTickets,
		),
	listPeers: () =>
		fetchCached<PeerSession[]>(queryKeys.peers(), apiRestClient.listPeers),
	listSharePeers: (shareId: string) =>
		fetchCached(queryKeys.sharePeers(shareId), () =>
			apiRestClient.listSharePeers(shareId),
		),
	getShareSyncProgress: (shareId: string) =>
		fetchCached<SyncProgress | null>(
			queryKeys.shareSyncProgress(shareId),
			() => apiRestClient.getShareSyncProgress(shareId),
			2_000,
		),
	listShareConflicts: (shareId: string) =>
		fetchCached<SyncConflictRecord[]>(
			queryKeys.shareConflicts(shareId),
			() => apiRestClient.listShareConflicts(shareId),
			5_000,
		),
	createShare: (input: ShareCreateInput) => createShareWithPolicy(input),
	joinShare: (input: ShareJoinInput) => joinShareWithPolicy(input),
	removeShare: (input: ShareRemoveInput) => removeShareWithPolicy(input),
	revokeTicket: (input: TicketRevokeInput) => revokeTicketWithPolicy(input),
	revokePeer: (peerId: string) => revokePeerWithPolicy(peerId),
	revokeSharePeer: (peerId: string, shareId: string) =>
		revokeSharePeerWithPolicy({ peerId, shareId }),
	updatePeerGrant: (input: PeerGrantUpdateInput) =>
		updatePeerGrantWithPolicy(input),
	issueShareTicket: (input: ShareTicketInput): Promise<ShareTicketOutput> =>
		issueShareTicketWithPolicy(input),
};
