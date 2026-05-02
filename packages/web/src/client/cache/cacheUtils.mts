import type { QueryClient } from "@tanstack/query-core";
import { apiQueryClient } from "./queryClient.mts";

export type Rollback = () => void;

export function patchQueryData<T>(
	queryKey: readonly unknown[],
	updater: (previous: T | undefined) => T,
	client: QueryClient = apiQueryClient,
): Rollback {
	const normalizedKey = queryKey;
	const previous = client.getQueryData<T>(normalizedKey);
	client.setQueryData<T>(normalizedKey, updater(previous));
	return () => {
		if (previous === undefined) {
			client.removeQueries({ queryKey: normalizedKey, exact: true });
			return;
		}
		client.setQueryData<T>(normalizedKey, previous);
	};
}

export function patchMatchingQueriesData<T>(
	queryKeyPrefix: readonly unknown[],
	updater: (previous: T | undefined) => T,
	client: QueryClient = apiQueryClient,
): Rollback {
	const normalizedPrefix = queryKeyPrefix;
	const previousEntries = client.getQueriesData<T>({
		queryKey: normalizedPrefix,
	});

	for (const [queryKey, previous] of previousEntries) {
		client.setQueryData<T>(queryKey, updater(previous));
	}

	return () => {
		for (const [queryKey, previous] of previousEntries) {
			if (previous === undefined) {
				client.removeQueries({ queryKey, exact: true });
				continue;
			}
			client.setQueryData<T>(queryKey, previous);
		}
	};
}

export async function invalidateQueryKeys(
	queryKeys: readonly (readonly unknown[])[],
	client: QueryClient = apiQueryClient,
): Promise<void> {
	await Promise.all(
		queryKeys.map((queryKey) =>
			client.invalidateQueries({ queryKey: queryKey }),
		),
	);
}

export async function markStale(
	queryKey: readonly unknown[],
	client: QueryClient = apiQueryClient,
): Promise<void> {
	await client.invalidateQueries({
		queryKey: queryKey,
		refetchType: "none",
	});
}

export function combineRollbacks(
	...rollbacks: Array<Rollback | undefined>
): Rollback {
	return () => {
		for (const rollback of rollbacks.reverse()) {
			rollback?.();
		}
	};
}
