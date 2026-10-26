const STORAGE_KEY = "kinhive.adminToken";

function storage(): Storage | null {
	try {
		return globalThis.localStorage ?? null;
	} catch {
		return null;
	}
}

/** The stored admin token, or `null` when none is available. */
export function getAdminToken(): string | null {
	const token = storage()?.getItem(STORAGE_KEY);
	return token && token.trim() ? token.trim() : null;
}

export function setAdminToken(token: string): void {
	storage()?.setItem(STORAGE_KEY, token.trim());
}

export function clearAdminToken(): void {
	storage()?.removeItem(STORAGE_KEY);
}

export function hasAdminToken(): boolean {
	return getAdminToken() !== null;
}

/**
 * Handle a `401` from the API. Only a request that carried the stored admin
 * token as its Bearer credential is authoritative about that credential: drop
 * it and reload into the startup gate then. A credential-free `401` (e.g. a
 * proxy challenge in front of the app) MUST NOT trigger the reload — the app
 * would boot into the same 401 and loop.
 */
export function handleUnauthorized(tokenWasSent: boolean): void {
	if (!tokenWasSent) {
		return;
	}
	clearAdminToken();
	const reload = globalThis.location?.reload?.bind(globalThis.location);
	if (reload) {
		reload();
	}
}
