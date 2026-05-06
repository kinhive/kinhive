// Spec: specs/ticket-lifecycle.md § "Ticket Issue / Revoke"
// Spec: specs/ui-components.md § "Optimistic Mutations (Cache Policies)"
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { IssuedTicket, PeerSession, Share } from "../api-contracts.mts";
import { apiRestClient } from "../api-rest.mts";
import {
	createShareWithPolicy,
	joinShareWithPolicy,
	removeShareWithPolicy,
	revokePeerWithPolicy,
	revokeTicketWithPolicy,
} from "./mutationPolicies.mts";
import { apiQueryClient } from "./queryClient.mts";
import { queryKeys } from "./queryKeys.mts";

function seed<T>(key: readonly unknown[], value: T): void {
	apiQueryClient.setQueryData([...key], value);
}

describe("mutation policies", () => {
	beforeEach(() => {
		apiQueryClient.clear();
		vi.restoreAllMocks();
	});

	it("optimistically inserts and rolls back createShare on failure", async () => {
		seed<Share[]>(queryKeys.shares(), []);
		vi.spyOn(apiRestClient, "createShare").mockRejectedValue(new Error("boom"));

		await expect(
			createShareWithPolicy({ name: "New", rootPath: "/tmp/new" }),
		).rejects.toThrow("boom");

		expect(
			apiQueryClient.getQueryData<Share[]>([...queryKeys.shares()]),
		).toEqual([]);
	});

	it("optimistically removes share and keeps removal on success", async () => {
		const shares: Share[] = [
			{
				id: "share-1",
				name: "A",
				createdAt: null,
				rootPath: "/tmp/a",
				capability: "Write",
			},
			{
				id: "share-2",
				name: "B",
				createdAt: null,
				rootPath: "/tmp/b",
				capability: "Read",
			},
		];
		seed<Share[]>(queryKeys.shares(), shares);
		seed(queryKeys.activity(), []);

		vi.spyOn(apiRestClient, "removeShare").mockResolvedValue(undefined);

		await removeShareWithPolicy({ shareId: "share-1" });

		expect(
			apiQueryClient.getQueryData<Share[]>([...queryKeys.shares()]),
		).toEqual([shares[1]]);
		expect(
			apiQueryClient.getQueryState([...queryKeys.activity()])?.isInvalidated,
		).toBe(true);
	});

	it("optimistically marks ticket revoked and rolls back on failure", async () => {
		const tickets: IssuedTicket[] = [
			{
				id: "ticket-1",
				shareId: "share-1",
				mode: "Read",
				ticket: "abc",
				status: "pending",
				createdAt: new Date().toISOString(),
				expiresAt: null,
				useCount: 0,
				constraints: [{ type: "max_uses", max: 1 }],
				constraintsLabel: "single-use",
			},
		];
		seed(queryKeys.ticketsIssued(), tickets);
		vi.spyOn(apiRestClient, "revokeTicket").mockRejectedValue(
			new Error("nope"),
		);

		await expect(revokeTicketWithPolicy({ id: "ticket-1" })).rejects.toThrow(
			"nope",
		);
		expect(
			apiQueryClient.getQueryData<IssuedTicket[]>([
				...queryKeys.ticketsIssued(),
			]),
		).toEqual(tickets);
	});

	it("optimistically removes peer and rolls back on failure", async () => {
		const peers: PeerSession[] = [
			{
				peerId: "peer-1",
				shareCount: 1,
				connectionPath: "direct",
				syncState: "idle",
				transferDirection: "idle",
			},
		];
		seed(queryKeys.peers(), peers);
		vi.spyOn(apiRestClient, "revokePeer").mockRejectedValue(new Error("bad"));

		await expect(revokePeerWithPolicy("peer-1")).rejects.toThrow("bad");
		expect(
			apiQueryClient.getQueryData<PeerSession[]>([...queryKeys.peers()]),
		).toEqual(peers);
	});

	it("optimistically adds joined-ticket entry and rolls back joinShare on failure", async () => {
		seed(queryKeys.shares(), [] as Share[]);
		seed(queryKeys.ticketsJoined(), []);
		vi.spyOn(apiRestClient, "joinShare").mockRejectedValue(
			new Error("join failed"),
		);

		await expect(
			joinShareWithPolicy({
				ticket: "tok",
				entitlementId: "ent",
				rootPath: "/tmp",
			}),
		).rejects.toThrow("join failed");

		expect(
			apiQueryClient.getQueryData<Share[]>([...queryKeys.shares()]),
		).toEqual([]);
		expect(apiQueryClient.getQueryData([...queryKeys.ticketsJoined()])).toEqual(
			[],
		);
	});
});
