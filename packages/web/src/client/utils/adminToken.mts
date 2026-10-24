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
 * Drop the stored token and return to the token gate. Called when the backend
 * rejects the current credential (401), e.g. after `admin.token` rotated.
 */
export function handleUnauthorized(): void {
	clearAdminToken();
	const reload = globalThis.location?.reload?.bind(globalThis.location);
	if (reload) {
		reload();
	}
}
