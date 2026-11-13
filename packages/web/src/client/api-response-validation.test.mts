import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiValidationError, apiRestClient } from "./api-rest.mts";
import { mockJsonResponse } from "./testUtils/fetchHarness.mts";

// Spec: specs/web-infrastructure.md § "Response Validation"

const validShare = {
	id: "share-1",
	name: "Test",
	createdAt: "2026-10-26T00:00:00Z",
	rootPath: "/tmp/test",
	capability: "Write",
};

const validNodeInfo = {
	nodeId: "node-1",
	nodeAddr: { nodeId: "node-1", addresses: ["/ip4/127.0.0.1/tcp/1"] },
	activeWatchers: 0,
	whitelistedPeers: 0,
	build: { version: "0.1.0", commit: "dev" },
};

const validSyncProgress = {
	shareId: "share-1",
	phase: "queued",
	processedItems: 0,
	totalItems: null,
	updatedAt: "2026-10-26T00:00:00Z",
	message: "",
	isError: false,
};

const validIssuedTicket = {
	id: "ticket-1",
	shareId: "share-1",
	mode: "Write",
	ticket: "shtk1_test",
	status: "pending",
	createdAt: "2026-10-26T00:00:00Z",
	useCount: 0,
	constraints: [],
	constraintsLabel: "",
};

describe("api response validation", () => {
	afterEach(() => {
		vi.restoreAllMocks();
	});

	// Spec: specs/web-infrastructure.md § "Response Validation" (WEBCLIENT-001)
	describe("well-shaped responses", () => {
		it("passes a valid list payload through unchanged", async () => {
			mockJsonResponse([validShare]);

			await expect(apiRestClient.listShares()).resolves.toEqual([validShare]);
		});

		it("passes a valid single-object payload through unchanged", async () => {
			mockJsonResponse(validNodeInfo);

			await expect(apiRestClient.getNodeInfo()).resolves.toEqual(validNodeInfo);
		});

		it("accepts nullable and absent optional fields per the spec", async () => {
			const sparseShares = [
				{ id: "share-2", capability: "Read" },
				{
					id: "share-3",
					name: null,
					createdAt: null,
					rootPath: null,
					capability: "Write",
				},
			];
			mockJsonResponse(sparseShares);

			await expect(apiRestClient.listShares()).resolves.toEqual(sparseShares);
		});

		it("passes a valid sync progress payload", async () => {
			mockJsonResponse(validSyncProgress);

			await expect(
				apiRestClient.getShareSyncProgress("share-1"),
			).resolves.toEqual(validSyncProgress);
		});

		it("passes a valid nested ticket payload", async () => {
			mockJsonResponse([validIssuedTicket]);

			await expect(apiRestClient.listIssuedTickets()).resolves.toEqual([
				validIssuedTicket,
			]);
		});
	});

	// Spec: specs/web-infrastructure.md § "Response Validation" (WEBCLIENT-001)
	describe("ill-shaped responses", () => {
		it("rejects a missing required field with a clean validation error", async () => {
			mockJsonResponse([{ name: "orphan" }]);

			const error = await apiRestClient.listShares().then(
				() => null,
				(caught: unknown) => caught,
			);

			expect(error).toBeInstanceOf(ApiValidationError);
			const validationError = error as ApiValidationError;
			expect(validationError.endpoint).toBe("sharesList");
			expect(validationError.message).toContain("sharesList");
			expect(validationError.issues.join(" ")).toContain("id");
		});

		it("rejects a wrong field type", async () => {
			mockJsonResponse({ id: 42, capability: "Write" });

			await expect(
				apiRestClient.createShare({ name: "t" }),
			).rejects.toBeInstanceOf(ApiValidationError);
		});

		it("rejects null where the spec requires a value", async () => {
			mockJsonResponse({ id: null, capability: "Write" });

			await expect(
				apiRestClient.createShare({ name: "t" }),
			).rejects.toBeInstanceOf(ApiValidationError);
		});

		it("rejects an unexpected enum value", async () => {
			mockJsonResponse({ id: "share-1", capability: "Admin" });

			await expect(
				apiRestClient.createShare({ name: "t" }),
			).rejects.toBeInstanceOf(ApiValidationError);
		});

		it("rejects a non-array payload on a list endpoint", async () => {
			mockJsonResponse({ not: "an array" });

			await expect(apiRestClient.listShares()).rejects.toBeInstanceOf(
				ApiValidationError,
			);
		});

		it("rejects a non-object payload on an object endpoint", async () => {
			mockJsonResponse([]);

			await expect(apiRestClient.getNodeInfo()).rejects.toBeInstanceOf(
				ApiValidationError,
			);
		});

		it("rejects null for the non-null sync progress response", async () => {
			mockJsonResponse(null);

			await expect(
				apiRestClient.getShareSyncProgress("share-1"),
			).rejects.toBeInstanceOf(ApiValidationError);
		});

		it("rejects an ill-shaped response on every endpoint except the discarded removeShare body", async () => {
			const calls: Array<[string, () => Promise<unknown>]> = [
				["getNodeInfo", () => apiRestClient.getNodeInfo()],
				["listShares", () => apiRestClient.listShares()],
				["createShare", () => apiRestClient.createShare({ name: "t" })],
				[
					"redeemInvite",
					() => apiRestClient.redeemInvite({ invite: "kinhive1_x" }),
				],
				[
					"createInvite",
					() =>
						apiRestClient.createInvite({
							spaceId: "space-1",
							linkTtlSecs: 3600,
						}),
				],
				["listInvites", () => apiRestClient.listInvites("space-1")],
				[
					"getShareSyncProgress",
					() => apiRestClient.getShareSyncProgress("share-1"),
				],
				["listMounts", () => apiRestClient.listMounts()],
				["listActivity", () => apiRestClient.listActivity()],
				["listIssuedTickets", () => apiRestClient.listIssuedTickets()],
				["listJoinedTickets", () => apiRestClient.listJoinedTickets()],
				["revokeTicket", () => apiRestClient.revokeTicket({ id: "ticket-1" })],
				[
					"updateTicketConstraints",
					() =>
						apiRestClient.updateTicketConstraints({
							id: "ticket-1",
							constraints: [],
						}),
				],
				["listPeers", () => apiRestClient.listPeers()],
				["revokePeer", () => apiRestClient.revokePeer({ peerId: "peer-1" })],
				[
					"updatePeerGrant",
					() =>
						apiRestClient.updatePeerGrant({
							peerId: "peer-1",
							shareId: "share-1",
							capability: "Write",
						}),
				],
				[
					"revokeSharePeer",
					() =>
						apiRestClient.revokeSharePeer({
							peerId: "peer-1",
							shareId: "share-1",
						}),
				],
				["listSharePeers", () => apiRestClient.listSharePeers("share-1")],
				[
					"listShareConflicts",
					() => apiRestClient.listShareConflicts("share-1"),
				],
				[
					"resolveConflict",
					() =>
						apiRestClient.resolveConflict({
							shareId: "share-1",
							relativePath: "a.txt",
							kind: "file_system_apply_error",
							strategy: "keep_local",
						}),
				],
				[
					"resolveAllConflicts",
					() =>
						apiRestClient.resolveAllConflicts({
							shareId: "share-1",
							strategy: "keep_local",
						}),
				],
				["listTrustGrants", () => apiRestClient.listTrustGrants()],
				["listDiscoverable", () => apiRestClient.listDiscoverable()],
				[
					"grantTrust",
					() =>
						apiRestClient.grantTrust({
							granteeNodeId: "peer-1",
							spaceId: "space-1",
						}),
				],
				[
					"revokeTrust",
					() =>
						apiRestClient.revokeTrust({
							granteeNodeId: "peer-1",
							spaceId: "space-1",
						}),
				],
			];

			for (const [name, call] of calls) {
				mockJsonResponse(null);
				await expect(call(), name).rejects.toBeInstanceOf(ApiValidationError);
			}

			mockJsonResponse({});
			await expect(
				apiRestClient.removeShare({ shareId: "share-1" }),
			).resolves.toBeUndefined();
		});
	});

	// Spec: specs/web-infrastructure.md § "Response Validation" (WEBCLIENT-002)
	describe("validation error details", () => {
		it("caps the issue list", async () => {
			mockJsonResponse(Array.from({ length: 20 }, () => ({})));

			const error = (await apiRestClient.listShares().then(
				() => null,
				(caught: unknown) => caught,
			)) as ApiValidationError;

			expect(error.issues).toHaveLength(10);
		});

		it("bounds the body excerpt", async () => {
			const noisyPayload = `[${Array.from({ length: 400 }, () => "0").join(",")}]`;
			const fetchMock = vi.fn().mockResolvedValue({
				ok: true,
				text: async () => noisyPayload,
			});
			vi.stubGlobal("fetch", fetchMock);

			const error = (await apiRestClient.listShares().then(
				() => null,
				(caught: unknown) => caught,
			)) as ApiValidationError;

			expect(error.excerpt.length).toBeLessThanOrEqual(500);
			expect(error.excerpt.length).toBeGreaterThan(0);
		});

		it("reports a non-JSON body as a clean validation error", async () => {
			const fetchMock = vi.fn().mockResolvedValue({
				ok: true,
				text: async () => "<html><body>502 Bad Gateway</body></html>",
			});
			vi.stubGlobal("fetch", fetchMock);

			const error = (await apiRestClient.listShares().then(
				() => null,
				(caught: unknown) => caught,
			)) as ApiValidationError;

			expect(error).toBeInstanceOf(ApiValidationError);
			expect(error.issues).toEqual(["response body is not valid JSON"]);
			expect(error.excerpt).toContain("502 Bad Gateway");
		});

		it("logs one console.error per rejected response", async () => {
			const consoleSpy = vi
				.spyOn(console, "error")
				.mockImplementation(() => {});
			mockJsonResponse(null);

			await expect(apiRestClient.listShares()).rejects.toBeInstanceOf(
				ApiValidationError,
			);

			expect(consoleSpy).toHaveBeenCalledTimes(1);
		});
	});
});
