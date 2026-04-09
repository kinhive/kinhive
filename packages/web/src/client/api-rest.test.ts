import { afterEach, describe, expect, it, vi } from "vitest";
import { apiRestClient } from "./api-rest.ts";

describe("apiRestClient", () => {
	afterEach(() => {
		vi.restoreAllMocks();
	});

	it("sends GET request for listShares", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => [],
		});
		vi.stubGlobal("fetch", fetchMock);

		await apiRestClient.listShares();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/sharesList",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends POST with payload for createShare", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => ({ id: "share-1" }),
		});
		vi.stubGlobal("fetch", fetchMock);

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
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => null,
		});
		vi.stubGlobal("fetch", fetchMock);

		await apiRestClient.getShareSyncProgress("share/with spaces");

		expect(fetchMock).toHaveBeenCalledTimes(1);
		const [url] = fetchMock.mock.calls[0] as [string, RequestInit];
		expect(url).toBe("/api/shareSyncProgress?shareId=share%2Fwith%20spaces");
	});

	it("throws helpful error for non-2xx response", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: false,
			statusText: "Bad Request",
			text: async () => "invalid payload",
		});
		vi.stubGlobal("fetch", fetchMock);

		await expect(
			apiRestClient.joinShare({ ticket: "bad-ticket" }),
		).rejects.toThrow("API Error: Bad Request invalid payload");
	});
});
