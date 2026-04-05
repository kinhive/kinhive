import { afterEach, describe, expect, it, vi } from "vitest";
import { trpcClient } from "./api.ts";

describe("trpcClient rpc fetch layer", () => {
	afterEach(() => {
		vi.restoreAllMocks();
	});

	it("sends GET request for query endpoints", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => ({ nodeId: "abc" }),
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.nodeInfo.query();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/nodeInfo",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends POST request with serialized body for mutations", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => ({ id: "s1" }),
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.shareCreate.mutate({
			name: "Test share",
			rootPath: "/tmp/share",
		});

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/shareCreate",
			expect.objectContaining({
				method: "POST",
				headers: { "Content-Type": "application/json" },
				body: JSON.stringify({ name: "Test share", rootPath: "/tmp/share" }),
			}),
		);
	});

	it("URL-encodes share id for sync progress query", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => null,
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.shareSyncProgress.query("share/with spaces");

		expect(fetchMock).toHaveBeenCalledTimes(1);
		const [url] = fetchMock.mock.calls[0] as [string, RequestInit];
		expect(url).toBe("/api/shareSyncProgress?shareId=share%2Fwith%20spaces");
	});

	it("sends GET request for mounts list", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => [],
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.mountsList.query();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/mounts",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends GET request for activity list", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => [],
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.activityList.query();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/activity",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends GET request for issued tickets", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => [],
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.issuedTickets.query();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/tickets/issued",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends POST request for ticket revoke", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => ({ id: "ticket-1", status: "revoked" }),
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.ticketRevoke.mutate({ id: "ticket-1" });

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/tickets/revoke",
			expect.objectContaining({
				method: "POST",
				headers: { "Content-Type": "application/json" },
				body: JSON.stringify({ id: "ticket-1" }),
			}),
		);
	});

	it("sends GET request for peers list", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => [],
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.peersList.query();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/peers",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends POST request for peer revoke", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => ({ peerId: "peer-1", revoked: true }),
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.peerRevoke.mutate({ peerId: "peer-1" });

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/peers/revoke",
			expect.objectContaining({
				method: "POST",
				headers: { "Content-Type": "application/json" },
				body: JSON.stringify({ peerId: "peer-1" }),
			}),
		);
	});

	it("URL-encodes share id for share peers query", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => [],
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.sharePeers.query("share/with spaces");

		expect(fetchMock).toHaveBeenCalledTimes(1);
		const [url] = fetchMock.mock.calls[0] as [string, RequestInit];
		expect(url).toBe("/api/sharePeers?shareId=share%2Fwith%20spaces");
	});

	it("throws helpful error on non-2xx responses", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: false,
			statusText: "Bad Request",
			text: async () => "invalid payload",
		});
		vi.stubGlobal("fetch", fetchMock);

		await expect(
			trpcClient.shareJoin.mutate({ ticket: "bad-ticket" }),
		).rejects.toThrow("API Error: Bad Request invalid payload");
	});

	it("sends POST request for share remove", async () => {
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			json: async () => ({}),
		});
		vi.stubGlobal("fetch", fetchMock);

		await trpcClient.shareRemove.mutate({ shareId: "share-1" });

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/shareRemove",
			expect.objectContaining({
				method: "POST",
				headers: { "Content-Type": "application/json" },
				body: JSON.stringify({ shareId: "share-1" }),
			}),
		);
	});
});
