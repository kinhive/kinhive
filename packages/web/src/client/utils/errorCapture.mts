import { getAdminToken } from "./adminToken.mts";

/** One client error as the backend records it. */
export interface ClientErrorReport {
	message: string;
	stack?: string;
	route: string;
}

const ENDPOINT = "/api/diagnostics/client-event";

/** Render an unknown rejection reason as a message and an optional stack. */
export function describeError(reason: unknown): {
	message: string;
	stack?: string;
} {
	if (reason instanceof Error) {
		return {
			message: reason.message || reason.name,
			stack: reason.stack,
		};
	}
	if (typeof reason === "string") {
		return { message: reason };
	}
	try {
		return { message: JSON.stringify(reason) };
	} catch {
		return { message: String(reason) };
	}
}

/** The route the client is on, for the report. */
export function currentRoute(): string {
	const location = globalThis.location;
	if (!location) {
		return "/";
	}
	return `${location.pathname ?? "/"}${location.search ?? ""}`;
}

/**
 * Post one report. Failures are swallowed on purpose: a diagnostics endpoint
 * that throws would turn every broken click into two errors, and the report is
 * best-effort by design.
 */
export async function reportClientError(
	report: ClientErrorReport,
): Promise<void> {
	const headers: Record<string, string> = {
		"Content-Type": "application/json",
	};
	const token = getAdminToken();
	if (token) {
		headers.Authorization = `Bearer ${token}`;
	}
	try {
		await fetch(ENDPOINT, {
			method: "POST",
			headers,
			body: JSON.stringify(report),
		});
	} catch {
		// Best effort: the ring is a convenience, not a delivery guarantee.
	}
}

/**
 * Install the global handlers. Returns a teardown so a test (or a hot reload)
 * can remove them again.
 */
export function installErrorCapture(): () => void {
	const target = globalThis as unknown as {
		addEventListener?: (
			type: string,
			listener: (event: unknown) => void,
		) => void;
		removeEventListener?: (
			type: string,
			listener: (event: unknown) => void,
		) => void;
	};
	if (!target.addEventListener || !target.removeEventListener) {
		return () => {};
	}

	const onError = (event: unknown): void => {
		const errorEvent = event as {
			error?: unknown;
			message?: string;
		};
		const described = describeError(errorEvent.error ?? errorEvent.message);
		void reportClientError({ ...described, route: currentRoute() });
	};

	const onRejection = (event: unknown): void => {
		const rejection = event as { reason?: unknown };
		const described = describeError(rejection.reason);
		void reportClientError({ ...described, route: currentRoute() });
	};

	target.addEventListener("error", onError);
	target.addEventListener("unhandledrejection", onRejection);

	return () => {
		target.removeEventListener?.("error", onError);
		target.removeEventListener?.("unhandledrejection", onRejection);
	};
}
