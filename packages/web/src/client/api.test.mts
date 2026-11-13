import { afterEach, describe, expect, it, vi } from "vitest";
import { apiRestClient } from "./api-rest.mts";
import {
	mockErrorResponse,
	mockJsonResponse,
} from "./testUtils/fetchHarness.mts";

// Spec: specs/web-infrastructure.md § "REST API Client"
describe("apiRestClient fetch layer", () => {
	afterEach(() => {
		vi.restoreAllMocks();
	});

	it("sends GET request for query endpoints", async () => {
		const fetchMock = mockJsonResponse({
			nodeId: "abc",
			nodeAddr: { nodeId: "abc", addresses: [] },
			activeWatchers: 0,
			whitelistedPeers: 0,
			build: { version: "0.1.0", commit: "dev" },
		});

		await apiRestClient.getNodeInfo();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/nodeInfo",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends POST request with serialized body for mutations", async () => {
		const fetchMock = mockJsonResponse({ id: "s1", capability: "Write" });

		await apiRestClient.createShare({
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

	it("sends GET request for mounts list", async () => {
		const fetchMock = mockJsonResponse([]);

		await apiRestClient.listMounts();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/mounts",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends GET request for activity list", async () => {
		const fetchMock = mockJsonResponse([]);

		await apiRestClient.listActivity();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/activity",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends GET request for issued tickets", async () => {
		const fetchMock = mockJsonResponse([]);

		await apiRestClient.listIssuedTickets();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/tickets/issued",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends POST request for ticket revoke", async () => {
		const fetchMock = mockJsonResponse({
			id: "ticket-1",
			shareId: "share-1",
			mode: "Write",
			ticket: "shtk1_test",
			status: "revoked",
			createdAt: "2026-10-26T00:00:00Z",
			useCount: 0,
			constraints: [],
			constraintsLabel: "",
		});

		await apiRestClient.revokeTicket({ id: "ticket-1" });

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
		const fetchMock = mockJsonResponse([]);

		await apiRestClient.listPeers();

		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock).toHaveBeenCalledWith(
			"/api/peers",
			expect.objectContaining({ method: "GET" }),
		);
	});

	it("sends POST request for peer revoke", async () => {
		const fetchMock = mockJsonResponse({ peerId: "peer-1", revoked: true });

		await apiRestClient.revokePeer({ peerId: "peer-1" });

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
		const fetchMock = mockJsonResponse([]);

		await apiRestClient.listSharePeers("share/with spaces");

		expect(fetchMock).toHaveBeenCalledTimes(1);
		const [url] = fetchMock.mock.calls[0] as [string, RequestInit];
		expect(url).toBe("/api/sharePeers?shareId=share%2Fwith%20spaces");
	});

	it("throws helpful error on non-2xx responses", async () => {
		mockErrorResponse();

		await expect(
			apiRestClient.redeemInvite({ invite: "kinhive1_bad" }),
		).rejects.toThrow("API Error: Bad Request invalid payload");
	});

	it("sends POST request for share remove", async () => {
		const fetchMock = mockJsonResponse({});

		await apiRestClient.removeShare({ shareId: "share-1" });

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
