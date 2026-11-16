export const queryKeys = {
	nodeInfo: () => ["node", "info"] as const,
	shares: () => ["shares", "list"] as const,
	shareDetail: (shareId: string) => ["shares", "detail", shareId] as const,
	sharePeers: (shareId: string) => ["shares", "peers", shareId] as const,
	shareSyncProgress: (shareId: string) =>
		["shares", "sync-progress", shareId] as const,
	shareConflicts: (shareId: string) =>
		["shares", "conflicts", shareId] as const,
	shareSelection: (shareId: string) =>
		["shares", "selection", shareId] as const,
	mounts: () => ["mounts", "list"] as const,
	activity: () => ["activity", "list"] as const,
	ticketsIssued: () => ["tickets", "issued"] as const,
	ticketsJoined: () => ["tickets", "joined"] as const,
	peers: () => ["peers", "list"] as const,
	trustGrants: () => ["trust", "grants"] as const,
	trustPeers: () => ["trust", "peers"] as const,
	trustDiscoverable: () => ["trust", "discoverable"] as const,
};

export type ApiQueryKey = ReturnType<
	(typeof queryKeys)[keyof typeof queryKeys]
>;
