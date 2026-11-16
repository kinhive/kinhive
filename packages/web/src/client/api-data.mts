import type {
	ActivityEvent,
	BulkConflictResolveInput,
	BulkConflictResolveResponse,
	ConflictResolveInput,
	ConflictResolveResponse,
	DiscoverableEntry,
	InviteCreateInput,
	InviteCreateResponse,
	InviteRedeemInput,
	IssuedTicket,
	JoinedTicket,
	MountInfo,
	NodeInfo,
	OutgoingTrustGrant,
	PeerGrantUpdateInput,
	PeerLabelInput,
	PeerSession,
	PeerTrustSummary,
	Share,
	ShareCreateInput,
	ShareRemoveInput,
	ShareSelection,
	ShareSelectionUpdateInput,
	SyncConflictRecord,
	SyncProgress,
	TicketRevokeInput,
	TrustGrantInput,
	TrustGrantResponse,
	TrustNewSpaceDefaultInput,
	TrustNewSpaceDefaultResponse,
	TrustRevokeInput,
	TrustRevokeResponse,
} from "./api-contracts.mts";
import { apiRestClient } from "./api-rest.mts";
import {
	createInviteWithPolicy,
	createShareWithPolicy,
	grantTrustWithPolicy,
	labelPeerWithPolicy,
	listDiscoverableCached,
	listPeerTrustCached,
	listTrustGrantsCached,
	redeemInviteWithPolicy,
	removeShareWithPolicy,
	resolveAllConflictsWithPolicy,
	resolveConflictWithPolicy,
	revokePeerWithPolicy,
	revokeSharePeerWithPolicy,
	revokeEntitlementWithPolicy,
	revokeTicketWithPolicy,
	revokeTrustWithPolicy,
	setNewSpaceDefaultWithPolicy,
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
	getShareSelection: (shareId: string) =>
		fetchCached<ShareSelection>(
			queryKeys.shareSelection(shareId),
			() => apiRestClient.getShareSelection(shareId),
			5_000,
		),
	putShareSelection: (shareId: string, input: ShareSelectionUpdateInput) =>
		apiRestClient.putShareSelection(shareId, input),
	createShare: (input: ShareCreateInput) => createShareWithPolicy(input),
	redeemInvite: (input: InviteRedeemInput) => redeemInviteWithPolicy(input),
	removeShare: (input: ShareRemoveInput) => removeShareWithPolicy(input),
	revokeTicket: (input: TicketRevokeInput) => revokeTicketWithPolicy(input),
	revokeEntitlement: (entitlementId: string) =>
		revokeEntitlementWithPolicy(entitlementId),
	revokePeer: (peerId: string) => revokePeerWithPolicy(peerId),
	labelPeer: (input: PeerLabelInput) => labelPeerWithPolicy(input),
	revokeSharePeer: (peerId: string, shareId: string) =>
		revokeSharePeerWithPolicy({ peerId, shareId }),
	updatePeerGrant: (input: PeerGrantUpdateInput) =>
		updatePeerGrantWithPolicy(input),
	createInvite: (input: InviteCreateInput): Promise<InviteCreateResponse> =>
		createInviteWithPolicy(input),
	resolveConflict: (
		input: ConflictResolveInput,
	): Promise<ConflictResolveResponse> => resolveConflictWithPolicy(input),
	resolveAllConflicts: (
		input: BulkConflictResolveInput,
	): Promise<BulkConflictResolveResponse> =>
		resolveAllConflictsWithPolicy(input),
	listTrustGrants: (): Promise<OutgoingTrustGrant[]> => listTrustGrantsCached(),
	listDiscoverable: (): Promise<DiscoverableEntry[]> =>
		listDiscoverableCached(),
	grantTrust: (input: TrustGrantInput): Promise<TrustGrantResponse> =>
		grantTrustWithPolicy(input),
	revokeTrust: (input: TrustRevokeInput): Promise<TrustRevokeResponse> =>
		revokeTrustWithPolicy(input),
	listPeerTrust: (): Promise<PeerTrustSummary[]> => listPeerTrustCached(),
	setNewSpaceDefault: (
		input: TrustNewSpaceDefaultInput,
	): Promise<TrustNewSpaceDefaultResponse> =>
		setNewSpaceDefaultWithPolicy(input),
};
