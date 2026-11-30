import { afterEach, describe, expect, it, vi } from "vitest";

import {
	currentRoute,
	describeError,
	installErrorCapture,
	reportClientError,
} from "../errorCapture.mts";

function stubLocation(pathname = "/folders", search = "?tab=all") {
	vi.stubGlobal("location", { pathname, search });
}

function stubFetch() {
	const fetchMock = vi.fn().mockResolvedValue({ ok: true, status: 204 });
	vi.stubGlobal("fetch", fetchMock);
	return fetchMock;
}

/** A minimal event target that records handlers and lets a test fire them. */
function stubEventTarget() {
	const handlers = new Map<string, (event: unknown) => void>();
	vi.stubGlobal(
		"addEventListener",
		(type: string, listener: (event: unknown) => void) => {
			handlers.set(type, listener);
		},
	);
	vi.stubGlobal("removeEventListener", (type: string) => {
		handlers.delete(type);
	});
	return {
		fire(type: string, event: unknown) {
			handlers.get(type)?.(event);
		},
		has(type: string) {
			return handlers.has(type);
		},
	};
}

describe("errorCapture", () => {
	afterEach(() => {
		vi.unstubAllGlobals();
		vi.restoreAllMocks();
	});

	it("posts one record for a thrown error", async () => {
		stubLocation();
		const fetchMock = stubFetch();
		const target = stubEventTarget();

		installErrorCapture();
		const error = new Error("boom");
		target.fire("error", { error });

		await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
		const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
		const body = JSON.parse(String(init.body)) as {
			message: string;
			stack?: string;
			route: string;
		};
		expect(body.message).toBe("boom");
		expect(body.stack).toContain("boom");
		expect(body.route).toBe("/folders?tab=all");
	});

	it("posts one record for an unhandled rejection", async () => {
		stubLocation("/shared", "");
		const fetchMock = stubFetch();
		const target = stubEventTarget();

		installErrorCapture();
		target.fire("unhandledrejection", { reason: new Error("rejected") });

		await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
		const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
		expect(url).toBe("/api/diagnostics/client-event");
		expect(JSON.parse(String(init.body)).message).toBe("rejected");
	});

	// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-002]
	it("posts to the diagnostics ingest, never the activity feed", async () => {
		stubLocation();
		const fetchMock = stubFetch();
		const target = stubEventTarget();

		installErrorCapture();
		target.fire("error", { message: "script error" });

		await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
		const [url] = fetchMock.mock.calls[0] as [string];
		expect(url).toBe("/api/diagnostics/client-event");
		expect(url).not.toContain("/api/activity");
	});

	it("removes both handlers on teardown", () => {
		stubLocation();
		stubFetch();
		const target = stubEventTarget();

		const teardown = installErrorCapture();
		expect(target.has("error")).toBe(true);
		expect(target.has("unhandledrejection")).toBe(true);

		teardown();
		expect(target.has("error")).toBe(false);
		expect(target.has("unhandledrejection")).toBe(false);
	});

	it("swallows a failed report instead of throwing", async () => {
		stubLocation();
		vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));

		await expect(
			reportClientError({ message: "x", route: "/" }),
		).resolves.toBeUndefined();
	});

	it("describes non-Error rejection reasons", () => {
		expect(describeError("plain string").message).toBe("plain string");
		expect(describeError({ code: 42 }).message).toBe('{"code":42}');
		expect(describeError(new Error("named")).stack).toBeDefined();
	});

	it("falls back to / when there is no location", () => {
		vi.stubGlobal("location", undefined);
		expect(currentRoute()).toBe("/");
	});
});
