// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

/**
 * The store's polling contract: request budget, the bounded folder sweep, the
 * progress gate and the hidden-tab pause.
 *
 * The store is a `.tsrx` module, so its `track`/`effect` calls are compiled by
 * the Ripple plugin and cannot be mocked away. Instead `startPolling` is
 * captured — the store hands it one task per tier — and the test drives those
 * tasks by hand, which is what a timer would do in the browser.
 */

type Tick = { task: () => Promise<void>; intervalMs: number };

const ticks: Tick[] = [];
let currentVisibility: DocumentVisibilityState = "visible";

vi.mock("../utils/polling.mts", () => ({
	startPolling: (
		task: () => Promise<void>,
		intervalMs: number,
		_options?: unknown,
	) => {
		ticks.push({ task, intervalMs });
		return () => {};
	},
}));

vi.mock("../utils/platform.mts", () => ({
	visibilityState: () => currentVisibility,
	onVisibilityChange: () => () => {},
}));

const calls = {
	getNodeInfo: 0,
	listPeers: 0,
	listActivity: 0,
	listShares: 0,
	listIssuedTickets: 0,
	listJoinedTickets: 0,
	listSharePeers: 0,
	listShareConflicts: 0,
	getShareSyncProgress: 0,
};

const sweptSharePeers: string[] = [];
const sweptShareConflicts: string[] = [];

const state = {
	shares: [] as { id: string; name: string; capability: "Read" | "Write" }[],
	peersByShare: {} as Record<string, { syncState: string }[]>,
	sharesFailure: null as string | null,
	peersFailure: null as string | null,
	peers: [] as { peerId: string; shareCount: number }[],
};

vi.mock("../api-data.mts", () => ({
	apiDataClient: {
		getNodeInfo: async () => {
			calls.getNodeInfo += 1;
			return {
				nodeId: "n",
				nodeAddr: { nodeId: "n", addresses: [], relayUrl: null },
				activeWatchers: 0,
				whitelistedPeers: 0,
			};
		},
		listPeers: async () => {
			calls.listPeers += 1;
			if (state.peersFailure) throw new Error(state.peersFailure);
			return state.peers;
		},
		listActivity: async () => {
			calls.listActivity += 1;
			return [];
		},
		listShares: async () => {
			calls.listShares += 1;
			if (state.sharesFailure) throw new Error(state.sharesFailure);
			return state.shares;
		},
		listIssuedTickets: async () => {
			calls.listIssuedTickets += 1;
			return [];
		},
		listJoinedTickets: async () => {
			calls.listJoinedTickets += 1;
			return [];
		},
		listSharePeers: async (shareId: string) => {
			calls.listSharePeers += 1;
			sweptSharePeers.push(shareId);
			return state.peersByShare[shareId] ?? [];
		},
		listShareConflicts: async (shareId: string) => {
			calls.listShareConflicts += 1;
			sweptShareConflicts.push(shareId);
			return [];
		},
		getShareSyncProgress: async (shareId: string) => {
			calls.getShareSyncProgress += 1;
			return {
				shareId,
				phase: "applying-plan",
				processedItems: 1,
				totalItems: 2,
				message: "",
				isError: false,
				updatedAt: new Date().toISOString(),
			};
		},
	},
}));

const { HOME_ROW_COUNT, MAX_FOLDERS_PER_TICK } =
	await import("./homeSummaryStore.tsrx");
const { HomeSummaryProbe, probeSummary, clearSummaryProbe } =
	await import("../testUtils/HomeSummaryProbe.tsrx");
const { mountComponent } = await import("../testUtils/mountComponent.mts");

/**
 * Mount the probe so the store gets a component context, then hand back the
 * live summary. Each call is a fresh mount, which is a fresh store.
 */
function mountStore() {
	clearSummaryProbe();
	const target = document.createElement("div");
	document.body.append(target);
	mountComponent(HomeSummaryProbe, { target, props: {} });
	return probeSummary();
}

function resetCalls() {
	for (const key of Object.keys(calls) as (keyof typeof calls)[])
		calls[key] = 0;
	sweptSharePeers.length = 0;
	sweptShareConflicts.length = 0;
}

function totalCalls(): number {
	return Object.values(calls).reduce((sum, value) => sum + value, 0);
}

function fastTick(): Tick {
	const tick = ticks.find((entry) => entry.intervalMs === 5_000);
	if (!tick) throw new Error("no fast tick registered");
	return tick;
}

function slowTick(): Tick {
	const tick = ticks.find((entry) => entry.intervalMs === 15_000);
	if (!tick) throw new Error("no slow tick registered");
	return tick;
}

function makeFolders(count: number) {
	return Array.from({ length: count }, (_, index) => ({
		id: `s-${index}`,
		name: `folder ${index}`,
		capability: "Write" as const,
	}));
}

function twentyFolders() {
	return makeFolders(20);
}

async function captureTick(run: () => Promise<void>): Promise<string[]> {
	sweptSharePeers.length = 0;
	sweptShareConflicts.length = 0;
	await run();
	expect(sweptShareConflicts).toHaveLength(sweptSharePeers.length);
	expect(new Set(sweptShareConflicts)).toEqual(new Set(sweptSharePeers));
	return [...sweptSharePeers];
}

function expectedTicksForFullSweep(count: number): number {
	if (count === 0) return 0;
	if (count <= HOME_ROW_COUNT) return 1;
	return Math.ceil(
		(count - HOME_ROW_COUNT) / (MAX_FOLDERS_PER_TICK - HOME_ROW_COUNT),
	);
}

function assertSweepInvariants(batch: string[], allIds: string[]): void {
	expect(batch.length).toBeLessThanOrEqual(MAX_FOLDERS_PER_TICK);
	expect(batch.length).toBe(Math.min(allIds.length, MAX_FOLDERS_PER_TICK));
	expect(new Set(batch).size).toBe(batch.length);
	for (const id of batch) {
		expect(allIds).toContain(id);
	}
	for (const homeId of allIds.slice(0, HOME_ROW_COUNT)) {
		expect(batch).toContain(homeId);
	}
}

beforeEach(() => {
	ticks.length = 0;
	resetCalls();
	currentVisibility = "visible";
	state.shares = twentyFolders();
	state.peersByShare = {};
	state.sharesFailure = null;
	state.peersFailure = null;
	state.peers = [];
});

afterEach(() => {
	vi.restoreAllMocks();
});

// Spec: specs/ui-components.md § "Attention Queue" [ATTN-005]
describe("useHomeSummary request budget", () => {
	it("keeps the worst-case rate under 3 req/s at 20 folders", async () => {
		const store = mountStore();
		await store.refresh();

		// One fast tick plus one slow tick is the worst case that can land in a
		// single 5 s window.
		const fastPerTick =
			calls.getNodeInfo +
			calls.listPeers +
			calls.listActivity +
			calls.listShares;
		expect(fastPerTick).toBe(4);

		const slowPerTick = totalCalls() - fastPerTick;
		// 2 invite lists + at most MAX_FOLDERS_PER_TICK folders x 2 calls, plus a
		// progress call only for a folder that reports a non-idle sync state.
		expect(slowPerTick).toBeLessThanOrEqual(2 + MAX_FOLDERS_PER_TICK * 3);

		const perSecond = fastPerTick / 5 + slowPerTick / 15;
		expect(perSecond).toBeLessThan(3);
	});

	it("sweeps at most the tick cap, rendered rows first", async () => {
		const store = mountStore();
		await store.refresh();

		expect(calls.listSharePeers).toBe(MAX_FOLDERS_PER_TICK);
		expect(calls.listShareConflicts).toBe(MAX_FOLDERS_PER_TICK);
	});

	it("covers every folder across successive ticks", async () => {
		const store = mountStore();
		await store.refresh();
		for (let tick = 0; tick < 5; tick += 1) {
			await slowTick().task();
		}
		// The sweep is bounded per tick but rotates, so 20 folders are covered
		// within six ticks (3 rendered rows + 3 rotated tail folders per tick).
		const allIds = state.shares.map((share) => share.id);
		expect(calls.listShareConflicts).toBeGreaterThanOrEqual(20);
		expect(new Set(sweptSharePeers)).toEqual(new Set(allIds));
		expect(new Set(sweptShareConflicts)).toEqual(new Set(allIds));
	});

	it("asks for progress only when a folder reports a state that has a snapshot", async () => {
		// `idle` has no snapshot at all and `completed` has nothing left to
		// report (SYNC-014), so neither is worth a request.
		state.peersByShare = {
			"s-0": [{ syncState: "syncing" }],
			"s-1": [{ syncState: "idle" }],
			"s-2": [{ syncState: "completed" }],
			"s-3": [{ syncState: "error" }],
		};
		const store = mountStore();
		await store.refresh();
		expect(calls.getShareSyncProgress).toBe(2);
	});

	it("pauses every poll while the tab is hidden", async () => {
		const store = mountStore();
		await store.refresh();
		resetCalls();

		currentVisibility = "hidden";
		await fastTick().task();
		await slowTick().task();

		expect(totalCalls()).toBe(0);
	});

	it("resumes on the next tick once the tab is visible again", async () => {
		const store = mountStore();
		await store.refresh();
		currentVisibility = "hidden";
		await fastTick().task();
		resetCalls();

		currentVisibility = "visible";
		await fastTick().task();
		expect(calls.getNodeInfo).toBe(1);
	});

	it("stops polling when the summary is not active", async () => {
		const store = mountStore();
		await store.refresh();
		store.setActive(false);
		resetCalls();

		await fastTick().task();
		await slowTick().task();
		expect(totalCalls()).toBe(0);
	});

	it("refreshes once on re-activation and then polls again", async () => {
		const store = mountStore();
		await store.refresh();
		store.setActive(false);
		resetCalls();

		store.setActive(true);
		// Re-activation refreshes immediately so the tab is never shown stale.
		expect(calls.getNodeInfo).toBe(1);

		await fastTick().task();
		expect(calls.getNodeInfo).toBe(2);
	});
});

// Spec: specs/ui-components.md § "Page-Level Error Surface" [ERRSURF-001]
// Spec: specs/ui-components.md § "Peer Entries" [PEERTAB-001]
describe("useHomeSummary failure and re-read surface", () => {
	it("reports a failed folder read instead of an empty list", async () => {
		state.sharesFailure =
			"API Error: Internal Server Error forced shares list failure";
		const store = mountStore();
		await store.refresh();

		expect(store.sharesError).toBe(
			"API Error: Internal Server Error forced shares list failure",
		);
		// The list is empty because the read failed, so the error is the only
		// thing that keeps the page from claiming the node owns no folders.
		expect(store.shares).toEqual([]);
	});

	it("clears the folder error on the next successful read", async () => {
		state.sharesFailure = "API Error: Internal Server Error";
		const store = mountStore();
		await store.refresh();
		expect(store.sharesError).not.toBeNull();

		state.sharesFailure = null;
		await store.refresh();
		expect(store.sharesError).toBeNull();
	});

	it("reports a failed peer read instead of an empty list", async () => {
		state.peersFailure = "API Error: Internal Server Error";
		const store = mountStore();
		await store.refresh();

		expect(store.peersError).toBe("API Error: Internal Server Error");
		expect(store.peers).toEqual([]);
		expect(store.peersLoading).toBe(false);
	});

	it("re-reads the peer list on demand", async () => {
		state.peers = [{ peerId: "peer-1", shareCount: 1 }];
		const store = mountStore();
		await store.refresh();
		expect(store.peers).toHaveLength(1);

		// The revoke removed the peer on the backend; the re-read is what makes
		// the tab's list agree without a tab round trip.
		state.peers = [];
		await store.refreshPeers();
		expect(store.peers).toEqual([]);
		expect(store.peersError).toBeNull();
	});

	it("reports a failed on-demand peer re-read without emptying the list", async () => {
		state.peers = [{ peerId: "peer-1", shareCount: 1 }];
		const store = mountStore();
		await store.refresh();

		state.peersFailure = "API Error: Internal Server Error";
		await store.refreshPeers();
		expect(store.peersError).toBe("API Error: Internal Server Error");
		expect(store.peers).toHaveLength(1);
	});
});

// Spec: specs/ui-components.md § "Attention Queue" [ATTN-001, ATTN-006]
describe("useHomeSummary derivation", () => {
	it("orders folders by their latest activity", async () => {
		const store = mountStore();
		await store.refresh();
		expect(store.orderedShares.map((entry) => entry.id).slice(0, 3)).toEqual([
			"s-0",
			"s-1",
			"s-2",
		]);
	});

	it("reports not degraded while the node answers", async () => {
		const store = mountStore();
		await store.refresh();
		expect(store.degraded).toBe(false);
		expect(store.lastSyncedAt).not.toBeNull();
	});

	it("exposes an empty queue when nothing needs attention", async () => {
		const store = mountStore();
		await store.refresh();
		expect(store.queue.total).toBe(0);
		expect(store.queue.items).toEqual([]);
	});
});

// Covers unrendered folder sweep and bounded tick rate across share counts.
describe("useHomeSummary folder sweep rotation", () => {
	it("makes no share sweep calls when there are zero folders", async () => {
		state.shares = [];
		const store = mountStore();

		const firstBatch = await captureTick(() => store.refresh());
		const secondBatch = await captureTick(() => slowTick().task());

		expect(firstBatch).toEqual([]);
		expect(secondBatch).toEqual([]);
		expect(calls.listSharePeers).toBe(0);
		expect(calls.listShareConflicts).toBe(0);
	});

	it.each([1, 3, 4, 5])(
		"sweeps all %i folders every tick with zero duplicates when under the tick cap",
		async (count) => {
			state.shares = makeFolders(count);
			const allIds = state.shares.map((share) => share.id);
			const store = mountStore();

			const tick0 = await captureTick(() => store.refresh());
			assertSweepInvariants(tick0, allIds);
			expect(new Set(tick0)).toEqual(new Set(allIds));

			const tick1 = await captureTick(() => slowTick().task());
			assertSweepInvariants(tick1, allIds);
			expect(new Set(tick1)).toEqual(new Set(allIds));
		},
	);

	it.each([6, 9, 12, 18])(
		"sweeps all %i folders without starvation across two full rotations",
		async (count) => {
			state.shares = makeFolders(count);
			const allIds = state.shares.map((share) => share.id);
			const ticksPerCycle = expectedTicksForFullSweep(count);
			const store = mountStore();

			const firstCycle = new Set<string>();
			for (let tick = 0; tick < ticksPerCycle; tick += 1) {
				const batch = await captureTick(() =>
					tick === 0 ? store.refresh() : slowTick().task(),
				);
				assertSweepInvariants(batch, allIds);
				for (const id of batch) firstCycle.add(id);
			}
			expect(firstCycle).toEqual(new Set(allIds));

			const secondCycle = new Set<string>();
			for (let tick = 0; tick < ticksPerCycle; tick += 1) {
				const batch = await captureTick(() => slowTick().task());
				assertSweepInvariants(batch, allIds);
				for (const id of batch) secondCycle.add(id);
			}
			expect(secondCycle).toEqual(new Set(allIds));
		},
	);

	it("sweeps tail folders s-9..s-11 for 12 folders in 3 ticks", async () => {
		state.shares = makeFolders(12);
		const allIds = state.shares.map((share) => share.id);
		const store = mountStore();

		const seen = new Set<string>();
		for (let tick = 0; tick < 3; tick += 1) {
			const batch = await captureTick(() =>
				tick === 0 ? store.refresh() : slowTick().task(),
			);
			assertSweepInvariants(batch, allIds);
			for (const id of batch) seen.add(id);
		}

		expect(seen).toEqual(new Set(allIds));
		expect(seen).toContain("s-9");
		expect(seen).toContain("s-10");
		expect(seen).toContain("s-11");
	});

	it("sweeps tail folders s-9..s-11 and s-15..s-17 for 18 folders in 5 ticks", async () => {
		state.shares = makeFolders(18);
		const allIds = state.shares.map((share) => share.id);
		const store = mountStore();

		const seen = new Set<string>();
		for (let tick = 0; tick < 5; tick += 1) {
			const batch = await captureTick(() =>
				tick === 0 ? store.refresh() : slowTick().task(),
			);
			assertSweepInvariants(batch, allIds);
			for (const id of batch) seen.add(id);
		}

		expect(seen).toEqual(new Set(allIds));
		for (const expectedId of ["s-9", "s-10", "s-11", "s-15", "s-16", "s-17"]) {
			expect(seen).toContain(expectedId);
		}
	});

	it("gives every tail folder equal duty across 2 ticks for 9 folders", async () => {
		state.shares = makeFolders(9);
		const allIds = state.shares.map((share) => share.id);
		const store = mountStore();

		const counts = new Map<string, number>();
		for (let tick = 0; tick < 2; tick += 1) {
			const batch = await captureTick(() =>
				tick === 0 ? store.refresh() : slowTick().task(),
			);
			assertSweepInvariants(batch, allIds);
			for (const id of batch) {
				counts.set(id, (counts.get(id) ?? 0) + 1);
			}
		}

		for (const homeId of allIds.slice(0, HOME_ROW_COUNT)) {
			expect(counts.get(homeId)).toBe(2);
		}
		for (const tailId of allIds.slice(HOME_ROW_COUNT)) {
			expect(counts.get(tailId)).toBe(1);
		}
	});

	it.each([7, 10, 13])(
		"covers all %i folders within ceil((N - HOME_ROW_COUNT) / (MAX_FOLDERS_PER_TICK - HOME_ROW_COUNT)) ticks",
		async (count) => {
			state.shares = makeFolders(count);
			const allIds = state.shares.map((share) => share.id);
			const ticksPerCycle = expectedTicksForFullSweep(count);
			const store = mountStore();

			const firstCycle = new Set<string>();
			for (let tick = 0; tick < ticksPerCycle; tick += 1) {
				const batch = await captureTick(() =>
					tick === 0 ? store.refresh() : slowTick().task(),
				);
				assertSweepInvariants(batch, allIds);
				for (const id of batch) firstCycle.add(id);
			}
			expect(firstCycle).toEqual(new Set(allIds));

			const secondCycle = new Set<string>();
			for (let tick = 0; tick < ticksPerCycle; tick += 1) {
				const batch = await captureTick(() => slowTick().task());
				assertSweepInvariants(batch, allIds);
				for (const id of batch) secondCycle.add(id);
			}
			expect(secondCycle).toEqual(new Set(allIds));
		},
	);

	it("wraps cursor cleanly when the folder list shrinks from 12 to 7 mid-sweep", async () => {
		state.shares = makeFolders(12);
		const store = mountStore();

		await captureTick(() => store.refresh());
		await captureTick(() => slowTick().task());

		state.shares = makeFolders(7);
		const shrunkIds = state.shares.map((share) => share.id);
		const seen = new Set<string>();

		const batch0 = await captureTick(() => fastTick().task());
		assertSweepInvariants(batch0, shrunkIds);
		for (const id of batch0) seen.add(id);

		const batch1 = await captureTick(() => slowTick().task());
		assertSweepInvariants(batch1, shrunkIds);
		for (const id of batch1) seen.add(id);

		expect(seen).toEqual(new Set(shrunkIds));
	});

	it("recovers cleanly when the folder list shrinks from 12 to 2, to 0, and grows back to 12", async () => {
		state.shares = makeFolders(12);
		const store = mountStore();

		await captureTick(() => store.refresh());
		await captureTick(() => slowTick().task());

		state.shares = makeFolders(2);
		const twoIds = state.shares.map((share) => share.id);
		const twoBatch0 = await captureTick(() => fastTick().task());
		assertSweepInvariants(twoBatch0, twoIds);
		expect(new Set(twoBatch0)).toEqual(new Set(twoIds));

		const twoBatch1 = await captureTick(() => slowTick().task());
		assertSweepInvariants(twoBatch1, twoIds);
		expect(new Set(twoBatch1)).toEqual(new Set(twoIds));

		state.shares = [];
		const emptyFast = await captureTick(() => fastTick().task());
		const emptySlow = await captureTick(() => slowTick().task());
		expect(emptyFast).toEqual([]);
		expect(emptySlow).toEqual([]);

		state.shares = makeFolders(12);
		const twelveIds = state.shares.map((share) => share.id);
		const seen = new Set<string>();
		const firstAfterGrow = await captureTick(() => fastTick().task());
		assertSweepInvariants(firstAfterGrow, twelveIds);
		for (const id of firstAfterGrow) seen.add(id);

		for (let tick = 0; tick < 2; tick += 1) {
			const batch = await captureTick(() => slowTick().task());
			assertSweepInvariants(batch, twelveIds);
			for (const id of batch) seen.add(id);
		}
		expect(seen).toEqual(new Set(twelveIds));
	});

	it("deduplicates duplicate share IDs per tick and sweeps all 12 unique shares without starvation", async () => {
		const uniqueShares = makeFolders(12);
		state.shares = [
			uniqueShares[0],
			uniqueShares[0],
			uniqueShares[1],
			uniqueShares[2],
			uniqueShares[1],
			uniqueShares[3],
			uniqueShares[4],
			uniqueShares[5],
			uniqueShares[3],
			...uniqueShares.slice(6),
			uniqueShares[11],
		];
		const uniqueIds = uniqueShares.map((share) => share.id);
		const store = mountStore();

		const seen = new Set<string>();
		for (let tick = 0; tick < 3; tick += 1) {
			const batch = await captureTick(() =>
				tick === 0 ? store.refresh() : slowTick().task(),
			);
			assertSweepInvariants(batch, uniqueIds);
			for (const id of batch) seen.add(id);
		}

		expect(seen).toEqual(new Set(uniqueIds));
	});
});
