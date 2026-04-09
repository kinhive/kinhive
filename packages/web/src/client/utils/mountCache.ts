import type { MountInfo } from "../api.ts";
import { apiRestClient } from "../api-rest.ts";
import { resolveMountForPath } from "./mountUtils.ts";

const CACHE_STALE_TIME = 30000; // 30 seconds

type MountCache = {
	mounts: MountInfo[];
	fetchedAt: number;
	isStale: boolean;
};

let globalCache: MountCache | null = null;
let isRefreshing = false;

export async function getMountsWithCache(): Promise<MountInfo[]> {
	const now = Date.now();

	// If we have a fresh cache, return it immediately
	if (globalCache && now - globalCache.fetchedAt < CACHE_STALE_TIME) {
		return globalCache.mounts;
	}

	// If cache is stale but exists, return stale data and revalidate in background
	if (globalCache && now - globalCache.fetchedAt >= CACHE_STALE_TIME) {
		// Revalidate in background without blocking
		if (!isRefreshing) {
			isRefreshing = true;
			apiRestClient
				.listMounts()
				.then((mounts) => {
					globalCache = {
						mounts,
						fetchedAt: Date.now(),
						isStale: false,
					};
				})
				.catch((err) => {
					console.error("Failed to refresh mounts cache:", err);
				})
				.finally(() => {
					isRefreshing = false;
				});
		}
		// Return stale data immediately
		return globalCache.mounts;
	}

	// No cache, must fetch
	isRefreshing = true;
	try {
		const mounts = await apiRestClient.listMounts();
		globalCache = {
			mounts,
			fetchedAt: Date.now(),
			isStale: false,
		};
		return mounts;
	} finally {
		isRefreshing = false;
	}
}

export function invalidateMountCache(): void {
	if (globalCache) {
		globalCache = {
			mounts: globalCache.mounts,
			fetchedAt: globalCache.fetchedAt,
			isStale: true,
		};
	}
}

export function clearMountCache(): void {
	globalCache = null;
}

/**
 * Check if a path resolves to a read-only mount.
 * Useful for validation before share creation or join.
 */
export function isPathReadOnly(path: string, mounts: MountInfo[]): boolean {
	const mount = resolveMountForPath(path, mounts);
	return mount?.isReadOnly ?? false;
}
