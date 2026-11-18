// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import {
	consumeAdminTokenRejected,
	getAdminToken,
	setAdminToken,
} from "./adminToken.mts";
import {
	COLLECTED_AT_HEADER,
	OBJECT_URL_REVOKE_DELAY_MS,
	fetchDiagnosticsBundle,
	saveBlob,
} from "./diagnosticsExport.mts";

// Spec: specs/api-surface.md § "Diagnostics Bundle"
describe("fetchDiagnosticsBundle", () => {
	afterEach(() => {
		vi.useRealTimers();
		localStorage.clear();
		sessionStorage.clear();
		vi.unstubAllGlobals();
		vi.restoreAllMocks();
	});

	it("attaches bearer token and uses filename from content-disposition on 200", async () => {
		setAdminToken("secret-token");
		const archiveBlob = new Blob([new Uint8Array([0x50, 0x4b, 0x03, 0x04])], {
			type: "application/zip",
		});
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			status: 200,
			statusText: "OK",
			headers: {
				get: (name: string) => {
					if (name === COLLECTED_AT_HEADER) {
						return "2026-11-18T00:00:00Z";
					}
					if (name === "content-disposition") {
						return 'attachment; filename="kinhive-diagnostics-0123456-2026-11-18T00:00:00Z.zip"';
					}
					return null;
				},
			},
			blob: async () => archiveBlob,
		});
		vi.stubGlobal("fetch", fetchMock);

		const bundle = await fetchDiagnosticsBundle();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith("/api/diagnostics/bundle", {
			headers: { Authorization: "Bearer secret-token" },
		});
		expect(bundle).toEqual({
			filename: "kinhive-diagnostics-0123456-2026-11-18T00:00:00Z.zip",
			blob: archiveBlob,
		});
	});

	it("omits Authorization without token and falls back to header or unknown filename", async () => {
		const archiveBlob = new Blob(["zip"]);
		const fetchMock = vi
			.fn()
			.mockResolvedValueOnce({
				ok: true,
				status: 200,
				statusText: "OK",
				headers: {
					get: (name: string) =>
						name === COLLECTED_AT_HEADER ? "2026-11-18T00:00:00Z" : null,
				},
				blob: async () => archiveBlob,
			})
			.mockResolvedValueOnce({
				ok: true,
				status: 200,
				statusText: "OK",
				headers: {
					get: () => null,
				},
				blob: async () => archiveBlob,
			});
		vi.stubGlobal("fetch", fetchMock);

		const withTimestamp = await fetchDiagnosticsBundle();
		expect(fetchMock).toHaveBeenNthCalledWith(1, "/api/diagnostics/bundle", {
			headers: {},
		});
		expect(withTimestamp.filename).toBe(
			"kinhive-diagnostics-2026-11-18T00:00:00Z.zip",
		);

		const withoutHeaders = await fetchDiagnosticsBundle();
		expect(withoutHeaders.filename).toBe("kinhive-diagnostics-unknown.zip");
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate"
	it("clears token, marks rejection, and reloads on 401 when token was sent", async () => {
		setAdminToken("stale-token");
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 401,
				statusText: "Unauthorized",
				headers: { get: () => null },
				text: async () => '{"error":"unauthorized"}',
			}),
		);

		await expect(fetchDiagnosticsBundle()).rejects.toThrow(
			"API Error: Unauthorized",
		);
		expect(getAdminToken()).toBeNull();
		expect(consumeAdminTokenRejected()).toBe(true);
		expect(reload).toHaveBeenCalledTimes(1);
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate"
	it("throws without reloading or flagging rejection on 401 when no token was sent", async () => {
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 401,
				statusText: "Unauthorized",
				headers: { get: () => null },
				text: async () => '{"error":"unauthorized"}',
			}),
		);

		await expect(fetchDiagnosticsBundle()).rejects.toThrow(
			"API Error: Unauthorized",
		);
		expect(reload).not.toHaveBeenCalled();
		expect(consumeAdminTokenRejected()).toBe(false);
	});

	it("preserves token and does not reload on non-401 error responses", async () => {
		setAdminToken("valid-token");
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 413,
				statusText: "Payload Too Large",
				headers: { get: () => null },
				text: async () => '{"error":"over cap"}',
			}),
		);

		await expect(fetchDiagnosticsBundle()).rejects.toThrow(
			'API Error: Payload Too Large {"error":"over cap"}',
		);
		expect(getAdminToken()).toBe("valid-token");
		expect(consumeAdminTokenRejected()).toBe(false);
		expect(reload).not.toHaveBeenCalled();
	});
});

describe("saveBlob", () => {
	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
		vi.restoreAllMocks();
	});

	it("triggers anchor download and defers URL.revokeObjectURL", () => {
		vi.useFakeTimers();
		const createObjectURL = vi.fn(() => "blob:diag-1");
		const revokeObjectURL = vi.fn();
		vi.stubGlobal("URL", { createObjectURL, revokeObjectURL });

		const clicked: Array<{
			href: string;
			download: string;
			rel: string;
			isConnected: boolean;
		}> = [];
		vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
			this: HTMLAnchorElement,
		) {
			clicked.push({
				href: this.href,
				download: this.download,
				rel: this.rel,
				isConnected: this.isConnected,
			});
		});

		const blob = new Blob(["zip"]);
		saveBlob(blob, "bundle.zip");

		expect(createObjectURL).toHaveBeenCalledTimes(1);
		expect(createObjectURL).toHaveBeenCalledWith(blob);
		expect(clicked).toEqual([
			{
				href: "blob:diag-1",
				download: "bundle.zip",
				rel: "noopener",
				isConnected: true,
			},
		]);
		expect(document.body.querySelectorAll("a")).toHaveLength(0);
		expect(revokeObjectURL).not.toHaveBeenCalled();

		vi.advanceTimersByTime(OBJECT_URL_REVOKE_DELAY_MS - 1);
		expect(revokeObjectURL).not.toHaveBeenCalled();

		vi.advanceTimersByTime(1);
		expect(revokeObjectURL).toHaveBeenCalledTimes(1);
		expect(revokeObjectURL).toHaveBeenCalledWith("blob:diag-1");
	});
});
