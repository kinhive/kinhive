import { QueryClient } from "@tanstack/query-core";

export const apiQueryClient = new QueryClient({
	defaultOptions: {
		queries: {
			retry: 1,
			staleTime: 5_000,
		},
	},
});
