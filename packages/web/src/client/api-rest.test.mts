import { afterEach, describe, expect, it, vi } from "vitest";
import { apiRestClient } from "./api-rest.mts";
import {
	mockErrorResponse,
	mockJsonResponse,
} from "./testUtils/fetchHarness.mts";

// Spec: specs/web-infrastructure.md § "REST API Client"
describe("apiRestClient", () => {
	afterEach(() => {
		vi.unstubAllGlobals();
		vi.restoreAllMocks();
	});

	it("sends GET request for listShares", async () => {
		const fetchMock = mockJsonResponse([]);

		await apiRestClient.listShares();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/sharesList",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends POST with payload for createShare", async () => {
		const fetchMock = mockJsonResponse({ id: "share-1", capability: "Write" });

		await apiRestClient.createShare({
			name: "Test",
			rootPath: "/tmp/test",
		});

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/shareCreate",
			expect.objectContaining({
				method: "POST",
				headers: { "Content-Type": "application/json" },
				body: JSON.stringify({ name: "Test", rootPath: "/tmp/test" }),
			}),
		);
	});

	it("URL-encodes share id for share sync progress", async () => {
		const fetchMock = mockJsonResponse({
			shareId: "share/with spaces",
			phase: "queued",
			processedItems: 0,
			updatedAt: "2026-10-26T00:00:00Z",
			message: "",
			isError: false,
		});

		await apiRestClient.getShareSyncProgress("share/with spaces");

		expect(fetchMock).toHaveBeenCalledTimes(1);
		const [url] = fetchMock.mock.calls[0] as [string, RequestInit];
		expect(url).toBe("/api/shareSyncProgress?shareId=share%2Fwith%20spaces");
	});

	it("throws helpful error for non-2xx response", async () => {
		mockErrorResponse();

		await expect(
			apiRestClient.redeemInvite({ invite: "kinhive1_bad" }),
		).rejects.toThrow("API Error: Bad Request invalid payload");
	});

	// Spec: specs/operator-auth.md § "Token Verification"
	it("attaches the admin bearer token when one is stored", async () => {
		const store = new Map<string, string>();
		vi.stubGlobal("localStorage", {
			getItem: (key: string) => store.get(key) ?? null,
			setItem: (key: string, value: string) => store.set(key, value),
			removeItem: (key: string) => store.delete(key),
		});
		store.set("kinhive.adminToken", "abc123");
		const fetchMock = mockJsonResponse([]);

		await apiRestClient.listShares();

		expect(fetchMock).toHaveBeenCalledWith(
			"/api/sharesList",
			expect.objectContaining({
				headers: {
					"Content-Type": "application/json",
					Authorization: "Bearer abc123",
				},
			}),
		);
		vi.unstubAllGlobals();
	});

	// Spec: specs/operator-auth.md § "Token Verification"
	it("drops the stored token on 401 responses", async () => {
		const store = new Map<string, string>();
		store.set("kinhive.adminToken", "abc123");
		vi.stubGlobal("localStorage", {
			getItem: (key: string) => store.get(key) ?? null,
			setItem: (key: string, value: string) => store.set(key, value),
			removeItem: (key: string) => store.delete(key),
		});
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 401,
				statusText: "Unauthorized",
				text: async () => "",
			}),
		);

		await expect(apiRestClient.listShares()).rejects.toThrow(
			"API Error: Unauthorized",
		);
		expect(store.has("kinhive.adminToken")).toBe(false);
		expect(reload).toHaveBeenCalledTimes(1);
		vi.unstubAllGlobals();
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate" (WEBGATE-002)
	it("does not reload on a 401 that carried no bearer token", async () => {
		const store = new Map<string, string>();
		vi.stubGlobal("localStorage", {
			getItem: (key: string) => store.get(key) ?? null,
			setItem: (key: string, value: string) => store.set(key, value),
			removeItem: (key: string) => store.delete(key),
		});
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 401,
				statusText: "Unauthorized",
				text: async () => "",
			}),
		);

		await expect(apiRestClient.listShares()).rejects.toThrow(
			"API Error: Unauthorized",
		);
		expect(reload).not.toHaveBeenCalled();
		vi.unstubAllGlobals();
	});

	it("returns null when getShareSyncProgress responds with 404 JSON", async () => {
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 404,
				statusText: "Not Found",
				text: async () => JSON.stringify({ error: "progress not found" }),
			}),
		);

		await expect(
			apiRestClient.getShareSyncProgress("share-1"),
		).resolves.toBeNull();
	});

	it("returns null when getShareSyncProgress responds with 404 non-JSON body", async () => {
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 404,
				statusText: "Not Found",
				text: async () => "<html>Not Found</html>",
			}),
		);

		await expect(
			apiRestClient.getShareSyncProgress("share-1"),
		).resolves.toBeNull();
	});

	it("still throws on 500 responses for getShareSyncProgress", async () => {
		const fetchMock = vi
			.fn()
			.mockResolvedValueOnce({
				ok: false,
				status: 500,
				statusText: "Internal Server Error",
				text: async () => '{"error":"db down"}',
			})
			.mockResolvedValueOnce({
				ok: false,
				status: 500,
				statusText: "Internal Server Error",
				text: async () => "upstream failure",
			});
		vi.stubGlobal("fetch", fetchMock);

		await expect(apiRestClient.getShareSyncProgress("share-1")).rejects.toThrow(
			'API Error: Internal Server Error {"error":"db down"}',
		);
		await expect(apiRestClient.getShareSyncProgress("share-1")).rejects.toThrow(
			"API Error: Internal Server Error upstream failure",
		);
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate"
	it("triggers handleUnauthorized on 401 for getShareSyncProgress", async () => {
		const store = new Map<string, string>();
		store.set("kinhive.adminToken", "abc123");
		const sessionStore = new Map<string, string>();
		vi.stubGlobal("localStorage", {
			getItem: (key: string) => store.get(key) ?? null,
			setItem: (key: string, value: string) => store.set(key, value),
			removeItem: (key: string) => store.delete(key),
		});
		vi.stubGlobal("sessionStorage", {
			getItem: (key: string) => sessionStore.get(key) ?? null,
			setItem: (key: string, value: string) => sessionStore.set(key, value),
			removeItem: (key: string) => sessionStore.delete(key),
		});
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 401,
				statusText: "Unauthorized",
				text: async () => '{"error":"unauthorized"}',
			}),
		);

		await expect(apiRestClient.getShareSyncProgress("share-1")).rejects.toThrow(
			"API Error: Unauthorized",
		);
		expect(store.has("kinhive.adminToken")).toBe(false);
		expect(sessionStore.get("kinhive.adminTokenRejected")).toBe("1");
		expect(reload).toHaveBeenCalledTimes(1);

		await expect(apiRestClient.getShareSyncProgress("share-1")).rejects.toThrow(
			"API Error: Unauthorized",
		);
		expect(reload).toHaveBeenCalledTimes(1);
	});

	it("still throws on 404 for non-nullable endpoints", async () => {
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 404,
				statusText: "Not Found",
				text: async () => '{"error":"not found"}',
			}),
		);

		await expect(apiRestClient.listShares()).rejects.toThrow(
			'API Error: Not Found {"error":"not found"}',
		);
	});
});
