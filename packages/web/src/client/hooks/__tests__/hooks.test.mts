/**
 * Tests for hook logic: useShares, useTickets, usePeers, useActivity, useNodeInfo, useMounts.
 *
 * Spec: specs/ticket-lifecycle.md § "Ticket Issue / Revoke"
 * Spec: specs/authorization.md § "Peer Revocation"
 *
 * These test the async action methods + error handling paths.
 * Ripple's `track` and `effect` are mocked to simple JS equivalents.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

// ── Mock ripple runtime ──────────────────────────────────────────────────────
vi.mock("ripple", () => ({
	track<T>(initial: T) {
		return { value: initial };
	},
	effect(_fn: () => unknown) {
		// Don't auto-run polling in tests
	},
}));

// ── Mock startPolling ────────────────────────────────────────────────────────
vi.mock("../../utils/polling.mts", () => ({
	startPolling: vi.fn(() => () => {}),
}));

// ── Mock apiDataClient ───────────────────────────────────────────────────────
const mockApiDataClient = {
	listShares: vi.fn(),
	createShare: vi.fn(),
	joinShare: vi.fn(),
	removeShare: vi.fn(),
	listIssuedTickets: vi.fn(),
	listJoinedTickets: vi.fn(),
	revokeTicket: vi.fn(),
	listPeers: vi.fn(),
	revokePeer: vi.fn(),
	listActivity: vi.fn(),
	getNodeInfo: vi.fn(),
	listMounts: vi.fn(),
};

vi.mock("../../api-data.mts", () => ({
	apiDataClient: mockApiDataClient,
}));

// ── Import hooks (after mocks registered) ────────────────────────────────────
const { useShares } = await import("../useShares.tsrx");
const { useTickets } = await import("../useTickets.tsrx");
const { usePeers } = await import("../usePeers.tsrx");
const { useActivity } = await import("../useActivity.tsrx");
const { useNodeInfo } = await import("../useNodeInfo.tsrx");
const { useMounts } = await import("../useMounts.tsrx");

// ── Helpers ──────────────────────────────────────────────────────────────────
beforeEach(() => {
	vi.clearAllMocks();
});

// ── useShares ────────────────────────────────────────────────────────────────

describe("useShares", () => {
	it("refreshShares populates shares on success", async () => {
		const fakeShares = [{ id: "s-1", name: "Share 1", capability: "Write" }];
		mockApiDataClient.listShares.mockResolvedValue(fakeShares);

		const hook = useShares();
		await hook.refreshShares();

		expect(hook.shares).toEqual(fakeShares);
		expect(hook.lastError).toBeNull();
	});

	it("refreshShares sets lastError on failure", async () => {
		mockApiDataClient.listShares.mockRejectedValue(new Error("network down"));

		const hook = useShares();
		await hook.refreshShares();

		expect(hook.shares).toEqual([]);
		expect(hook.lastError).toBe("network down");
	});

	it("createShare calls API then refreshes list", async () => {
		const created = { id: "s-new", name: "New Share" };
		mockApiDataClient.createShare.mockResolvedValue(created);
		mockApiDataClient.listShares.mockResolvedValue([created]);

		const hook = useShares();
		const result = await hook.createShare("New Share", "/tmp/root");

		expect(result).toEqual(created);
		expect(mockApiDataClient.createShare).toHaveBeenCalledWith({
			name: "New Share",
			rootPath: "/tmp/root",
		});
		expect(mockApiDataClient.listShares).toHaveBeenCalled();
		expect(hook.shares).toEqual([created]);
	});

	it("createShare sets lastError and rethrows on failure", async () => {
		mockApiDataClient.createShare.mockRejectedValue(new Error("create failed"));

		const hook = useShares();
		await expect(hook.createShare("Bad")).rejects.toThrow("create failed");
		expect(hook.lastError).toBe("create failed");
	});

	it("joinShare splits ticket#entitlementId correctly", async () => {
		const joined = { id: "s-joined" };
		mockApiDataClient.joinShare.mockResolvedValue(joined);
		mockApiDataClient.listShares.mockResolvedValue([joined]);

		const hook = useShares();
		await hook.joinShare("ticket-abc#ent-123", "/mirror");

		expect(mockApiDataClient.joinShare).toHaveBeenCalledWith({
			ticket: "ticket-abc",
			entitlementId: "ent-123",
			rootPath: "/mirror",
		});
	});

	it("joinShare works without entitlement id", async () => {
		mockApiDataClient.joinShare.mockResolvedValue({ id: "s-j" });
		mockApiDataClient.listShares.mockResolvedValue([]);

		const hook = useShares();
		await hook.joinShare("ticket-only");

		expect(mockApiDataClient.joinShare).toHaveBeenCalledWith({
			ticket: "ticket-only",
			entitlementId: undefined,
			rootPath: undefined,
		});
	});

	it("removeShare calls API then refreshes", async () => {
		mockApiDataClient.removeShare.mockResolvedValue(undefined);
		mockApiDataClient.listShares.mockResolvedValue([]);

		const hook = useShares();
		await hook.removeShare("s-del");

		expect(mockApiDataClient.removeShare).toHaveBeenCalledWith({
			shareId: "s-del",
		});
		expect(hook.shares).toEqual([]);
	});

	it("removeShare sets lastError and rethrows on failure", async () => {
		mockApiDataClient.removeShare.mockRejectedValue(new Error("rm failed"));

		const hook = useShares();
		await expect(hook.removeShare("s-x")).rejects.toThrow("rm failed");
		expect(hook.lastError).toBe("rm failed");
	});
});

// ── useTickets ───────────────────────────────────────────────────────────────

describe("useTickets", () => {
	it("refreshTickets fetches both issued and joined in parallel", async () => {
		const issued = [{ id: "it-1", status: "Pending" }];
		const joined = [{ id: "jt-1", share_id: "s-1" }];
		mockApiDataClient.listIssuedTickets.mockResolvedValue(issued);
		mockApiDataClient.listJoinedTickets.mockResolvedValue(joined);

		const hook = useTickets();
		await hook.refreshTickets();

		expect(hook.issuedTickets).toEqual(issued);
		expect(hook.joinedTickets).toEqual(joined);
		expect(hook.ticketsError).toBeNull();
	});

	it("refreshTickets sets error when one fetch fails", async () => {
		mockApiDataClient.listIssuedTickets.mockRejectedValue(
			new Error("tickets error"),
		);
		mockApiDataClient.listJoinedTickets.mockResolvedValue([]);

		const hook = useTickets();
		await hook.refreshTickets();

		expect(hook.ticketsError).toBe("tickets error");
	});

	it("revokeIssuedTicket calls API then refreshes", async () => {
		mockApiDataClient.revokeTicket.mockResolvedValue(undefined);
		mockApiDataClient.listIssuedTickets.mockResolvedValue([]);
		mockApiDataClient.listJoinedTickets.mockResolvedValue([]);

		const hook = useTickets();
		await hook.revokeIssuedTicket("it-revoke");

		expect(mockApiDataClient.revokeTicket).toHaveBeenCalledWith({
			id: "it-revoke",
		});
	});

	it("revokeIssuedTicket sets error on failure", async () => {
		mockApiDataClient.revokeTicket.mockRejectedValue(new Error("revoke err"));

		const hook = useTickets();
		await hook.revokeIssuedTicket("it-bad");

		expect(hook.ticketsError).toBe("revoke err");
	});
});

// ── usePeers ─────────────────────────────────────────────────────────────────

describe("usePeers", () => {
	it("refreshPeers populates peers and clears loading", async () => {
		const fakePeers = [{ nodeId: "peer-1" }];
		mockApiDataClient.listPeers.mockResolvedValue(fakePeers);

		const hook = usePeers();
		expect(hook.peersLoading).toBe(true);

		await hook.refreshPeers();

		expect(hook.peers).toEqual(fakePeers);
		expect(hook.peersLoading).toBe(false);
		expect(hook.peersError).toBeNull();
	});

	it("refreshPeers sets error and clears loading on failure", async () => {
		mockApiDataClient.listPeers.mockRejectedValue(
			new Error("peer fetch failed"),
		);

		const hook = usePeers();
		await hook.refreshPeers();

		expect(hook.peersError).toBe("peer fetch failed");
		expect(hook.peersLoading).toBe(false);
	});

	it("revokePeer calls API then refreshes", async () => {
		mockApiDataClient.revokePeer.mockResolvedValue(undefined);
		mockApiDataClient.listPeers.mockResolvedValue([]);

		const hook = usePeers();
		await hook.revokePeer("peer-del");

		expect(mockApiDataClient.revokePeer).toHaveBeenCalledWith("peer-del");
		expect(mockApiDataClient.listPeers).toHaveBeenCalled();
	});

	it("revokePeer sets error on failure", async () => {
		mockApiDataClient.revokePeer.mockRejectedValue(
			new Error("revoke peer err"),
		);

		const hook = usePeers();
		await hook.revokePeer("peer-bad");

		expect(hook.peersError).toBe("revoke peer err");
	});
});

// ── useActivity ──────────────────────────────────────────────────────────────

describe("useActivity", () => {
	it("refreshActivity populates events on success", async () => {
		const events = [{ id: "act-1", kind: "ShareCreated" }];
		mockApiDataClient.listActivity.mockResolvedValue(events);

		const hook = useActivity();
		await hook.refreshActivity();

		expect(hook.activity).toEqual(events);
		expect(hook.activityError).toBeNull();
	});

	it("refreshActivity sets error on failure", async () => {
		mockApiDataClient.listActivity.mockRejectedValue(new Error("activity err"));

		const hook = useActivity();
		await hook.refreshActivity();

		expect(hook.activityError).toBe("activity err");
	});
});

// ── useNodeInfo ──────────────────────────────────────────────────────────────

describe("useNodeInfo", () => {
	it("refreshNodeInfo populates info on success", async () => {
		const info = { nodeId: "node-abc", version: "0.1.0" };
		mockApiDataClient.getNodeInfo.mockResolvedValue(info);

		const hook = useNodeInfo();
		await hook.refreshNodeInfo();

		expect(hook.nodeInfo).toEqual(info);
		expect(hook.nodeInfoError).toBeNull();
	});

	it("nodeInfo starts as null", () => {
		const hook = useNodeInfo();
		expect(hook.nodeInfo).toBeNull();
	});

	it("refreshNodeInfo sets error on failure", async () => {
		mockApiDataClient.getNodeInfo.mockRejectedValue(new Error("node err"));

		const hook = useNodeInfo();
		await hook.refreshNodeInfo();

		expect(hook.nodeInfoError).toBe("node err");
	});
});

// ── useMounts ────────────────────────────────────────────────────────────────

describe("useMounts", () => {
	it("refreshMounts populates mounts and clears loading", async () => {
		const fakeMounts = [{ path: "/tmp/mount1" }];
		mockApiDataClient.listMounts.mockResolvedValue(fakeMounts);

		const hook = useMounts();
		expect(hook.mountsLoading).toBe(true);

		await hook.refreshMounts();

		expect(hook.mounts).toEqual(fakeMounts);
		expect(hook.mountsLoading).toBe(false);
		expect(hook.mountsError).toBeNull();
	});

	it("refreshMounts sets error and clears loading on failure", async () => {
		mockApiDataClient.listMounts.mockRejectedValue(new Error("mount err"));

		const hook = useMounts();
		await hook.refreshMounts();

		expect(hook.mountsError).toBe("mount err");
		expect(hook.mountsLoading).toBe(false);
	});
});
