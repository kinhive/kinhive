import type { QueryKey } from "@tanstack/query-core";

export const queryKeys = {
	nodeInfo: () => ["node", "info"] as const,
	shares: () => ["shares", "list"] as const,
	shareDetail: (shareId: string) => ["shares", "detail", shareId] as const,
	sharePeers: (shareId: string) => ["shares", "peers", shareId] as const,
	shareSyncProgress: (shareId: string) =>
		["shares", "sync-progress", shareId] as const,
	mounts: () => ["mounts", "list"] as const,
	activity: () => ["activity", "list"] as const,
	ticketsIssued: () => ["tickets", "issued"] as const,
	ticketsJoined: () => ["tickets", "joined"] as const,
	peers: () => ["peers", "list"] as const,
};

export type ApiQueryKey = ReturnType<
	(typeof queryKeys)[keyof typeof queryKeys]
>;

export function toQueryKey(key: readonly unknown[]): QueryKey {
	return [...key];
}
