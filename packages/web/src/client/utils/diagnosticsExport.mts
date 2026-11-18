import { getAdminToken, handleUnauthorized } from "./adminToken.mts";

/** The bundle's collection timestamp, as the response header carries it. */
export const COLLECTED_AT_HEADER = "x-kinhive-collected-at";

/** Delay before revoking the temporary object URL so the browser can start the download. */
export const OBJECT_URL_REVOKE_DELAY_MS = 60_000;

export interface DiagnosticsBundle {
	filename: string;
	blob: Blob;
}

/**
 * Save a blob through an object URL, then release the URL.
 *
 * Kept separate from the fetch so a test can assert the save without a real
 * download.
 */
export function saveBlob(blob: Blob, filename: string): void {
	const url = URL.createObjectURL(blob);
	const anchor = document.createElement("a");
	anchor.href = url;
	anchor.download = filename;
	anchor.rel = "noopener";
	document.body.appendChild(anchor);
	anchor.click();
	anchor.remove();
	setTimeout(() => URL.revokeObjectURL(url), OBJECT_URL_REVOKE_DELAY_MS);
}

/**
 * Fetch the diagnostics archive as a binary response.
 *
 * Deliberately not routed through the JSON `request()` helper: that helper runs
 * a zod schema over every body and would reject a zip. The proxy streams the
 * response through unchanged, so a plain `fetch` is all this needs.
 */
export async function fetchDiagnosticsBundle(): Promise<DiagnosticsBundle> {
	const headers: Record<string, string> = {};
	const token = getAdminToken();
	if (token) {
		headers.Authorization = `Bearer ${token}`;
	}

	const response = await fetch("/api/diagnostics/bundle", { headers });
	if (response.status === 401) {
		handleUnauthorized(token !== null);
		throw new Error("API Error: Unauthorized");
	}
	if (!response.ok) {
		throw new Error(
			`API Error: ${response.statusText} ${await response.text()}`,
		);
	}

	const collectedAt = response.headers.get(COLLECTED_AT_HEADER) ?? "unknown";
	const disposition = response.headers.get("content-disposition") ?? "";
	const named = /filename="([^"]+)"/.exec(disposition)?.[1];
	const filename = named ?? `kinhive-diagnostics-${collectedAt}.zip`;

	return { filename, blob: await response.blob() };
}
