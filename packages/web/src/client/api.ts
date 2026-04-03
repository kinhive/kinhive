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
		mutate: (input: { docId: string; mode: "Read" | "Write" }) =>
			rpcFetch("shareTicket", "POST", input) as Promise<{ ticket: string }>,
	},
	shareJoin: {
		mutate: (input: { ticket: string; rootPath?: string }) =>
			rpcFetch("shareJoin", "POST", input) as Promise<Share>,
	},
	shareSyncProgress: {
		query: (shareId: string) =>
			rpcFetch(
				`shareSyncProgress?shareId=${encodeURIComponent(shareId)}`,
				"GET",
			) as Promise<SyncProgress | null>,
	},
};

// Dummy export to satisfy any type imports expecting tRPC backend router shape
export type BackendRouter = unknown;
