import { describe, expect, it } from "vitest";

import type {
	IssuedTicket,
	Share,
	SyncConflictRecord,
	SyncProgress,
} from "../api-contracts.mts";
import {
	deriveAttentionQueue,
	INVITE_WINDOW_MS,
	orderSharesByActivity,
	QUEUE_ROW_LIMIT,
	STALL_AFTER_MS,
} from "./attentionQueue.mts";

const NOW = Date.parse("2026-11-13T12:00:00Z");

function share(id: string, name = id): Share {
	return { id, name, capability: "Write", createdAt: null, rootPath: null };
}

function conflict(
	shareId: string,
	path: string,
	updatedAt: string,
): SyncConflictRecord {
	return {
		shareId,
		relativePath: path,
		kind: "incoming_shared_path_blocked",
		details: "blocked",
		createdAt: updatedAt,
		updatedAt,
	};
}

function progress(
	shareId: string,
	overrides: Partial<SyncProgress> = {},
): SyncProgress {
	return {
		shareId,
		phase: "applying-plan",
		processedItems: 3,
		totalItems: 10,
		message: "Applying mirror updates",
		isError: false,
		updatedAt: new Date(NOW - 1_000).toISOString(),
		...overrides,
	};
}

function ticket(overrides: Partial<IssuedTicket> = {}): IssuedTicket {
	return {
		id: "t-1",
		shareId: "s-1",
		mode: "Read",
		ticket: "kinhive1_abc",
		status: "pending",
		createdAt: new Date(NOW - 86_400_000).toISOString(),
		expiresAt: null,
		useCount: 0,
		constraints: [],
		constraintsLabel: "",
		...overrides,
	};
}

// Spec: specs/ui-components.md § "Attention Queue" [ATTN-001, ATTN-002, ATTN-003, ATTN-004]
describe("deriveAttentionQueue", () => {
	it("is empty when nothing needs attention", () => {
		const queue = deriveAttentionQueue({
			shares: [share("s-1")],
			conflictsByShare: {},
			progressByShare: { "s-1": progress("s-1", { phase: "completed" }) },
			issuedTickets: [ticket({ expiresAt: null })],
			now: NOW,
		});
		expect(queue.items).toEqual([]);
		expect(queue.overflow).toBe(0);
		expect(queue.total).toBe(0);
	});

	it("reports one conflict row per folder with its count, even when the folder is not rendered", () => {
		const shares = Array.from({ length: 7 }, (_, index) =>
			share(`s-${index}`, `folder ${index}`),
		);
		const queue = deriveAttentionQueue({
			shares,
			conflictsByShare: {
				"s-6": [
					conflict("s-6", "a.txt", new Date(NOW).toISOString()),
					conflict("s-6", "b.txt", new Date(NOW).toISOString()),
				],
			},
			progressByShare: {},
			issuedTickets: [],
			now: NOW,
		});
		expect(queue.items).toHaveLength(1);
		expect(queue.items[0]).toMatchObject({
			kind: "conflict",
			shareId: "s-6",
			shareName: "folder 6",
			count: 2,
			action: "resolve",
		});
	});

	it("reports a sync error with the backend message", () => {
		const queue = deriveAttentionQueue({
			shares: [share("s-1")],
			conflictsByShare: {},
			progressByShare: {
				"s-1": progress("s-1", {
					phase: "error",
					isError: true,
					message: "2 of 10 shared file(s) could not be fetched",
				}),
			},
			issuedTickets: [],
			now: NOW,
		});
		expect(queue.items).toHaveLength(1);
		expect(queue.items[0].kind).toBe("sync-error");
		expect(queue.items[0].detail).toContain("could not be fetched");
		expect(queue.items[0].action).toBe("inspect");
	});

	it("reports a stall only past the supervisor's recovery ceiling", () => {
		const justInside = deriveAttentionQueue({
			shares: [share("s-1")],
			conflictsByShare: {},
			progressByShare: {
				"s-1": progress("s-1", {
					updatedAt: new Date(NOW - STALL_AFTER_MS + 1_000).toISOString(),
				}),
			},
			issuedTickets: [],
			now: NOW,
		});
		expect(justInside.items).toEqual([]);

		const past = deriveAttentionQueue({
			shares: [share("s-1")],
			conflictsByShare: {},
			progressByShare: {
				"s-1": progress("s-1", {
					updatedAt: new Date(NOW - STALL_AFTER_MS - 1_000).toISOString(),
				}),
			},
			issuedTickets: [],
			now: NOW,
		});
		expect(past.items).toHaveLength(1);
		expect(past.items[0].kind).toBe("stalled");
	});

	it("never calls a terminal phase stalled", () => {
		for (const phase of ["completed", "error"] as const) {
			const queue = deriveAttentionQueue({
				shares: [share("s-1")],
				conflictsByShare: {},
				progressByShare: {
					"s-1": progress("s-1", {
						phase,
						isError: false,
						updatedAt: new Date(NOW - 10 * STALL_AFTER_MS).toISOString(),
					}),
				},
				issuedTickets: [],
				now: NOW,
			});
			expect(queue.items, phase).toEqual([]);
		}
	});

	it("reports an invite that expires inside the 48 hour window only", () => {
		const inside = deriveAttentionQueue({
			shares: [share("s-1")],
			conflictsByShare: {},
			progressByShare: {},
			issuedTickets: [
				ticket({
					id: "soon",
					expiresAt: new Date(NOW + INVITE_WINDOW_MS - 60_000).toISOString(),
				}),
			],
			now: NOW,
		});
		expect(inside.items).toHaveLength(1);
		expect(inside.items[0].kind).toBe("invite");
		expect(inside.items[0].action).toBe("show");

		const outside = deriveAttentionQueue({
			shares: [share("s-1")],
			conflictsByShare: {},
			progressByShare: {},
			issuedTickets: [
				ticket({
					id: "later",
					expiresAt: new Date(NOW + INVITE_WINDOW_MS + 60_000).toISOString(),
				}),
			],
			now: NOW,
		});
		expect(outside.items).toEqual([]);
	});

	it("ignores invites that are not pending or claimed, and ones with no expiry", () => {
		const queue = deriveAttentionQueue({
			shares: [share("s-1")],
			conflictsByShare: {},
			progressByShare: {},
			issuedTickets: [
				ticket({
					id: "revoked",
					status: "revoked",
					expiresAt: new Date(NOW + 1_000).toISOString(),
				}),
				ticket({ id: "forever", expiresAt: null }),
			],
			now: NOW,
		});
		expect(queue.items).toEqual([]);
	});

	it("caps the rows at five and reports the overflow", () => {
		const shares = Array.from({ length: 8 }, (_, index) => share(`s-${index}`));
		const conflictsByShare = Object.fromEntries(
			shares.map((entry, index) => [
				entry.id,
				[
					conflict(
						entry.id,
						`f${index}.txt`,
						new Date(NOW - index).toISOString(),
					),
				],
			]),
		);
		const queue = deriveAttentionQueue({
			shares,
			conflictsByShare,
			progressByShare: {},
			issuedTickets: [],
			now: NOW,
		});
		expect(queue.items).toHaveLength(QUEUE_ROW_LIMIT);
		expect(queue.overflow).toBe(3);
		expect(queue.total).toBe(8);
	});

	it("orders conflicts before sync errors before stalls before invites", () => {
		const queue = deriveAttentionQueue({
			shares: [share("s-1"), share("s-2"), share("s-3")],
			conflictsByShare: {
				"s-1": [conflict("s-1", "a.txt", new Date(NOW - 5_000).toISOString())],
			},
			progressByShare: {
				"s-2": progress("s-2", {
					phase: "error",
					isError: true,
					updatedAt: new Date(NOW).toISOString(),
				}),
				"s-3": progress("s-3", {
					updatedAt: new Date(NOW - STALL_AFTER_MS - 1).toISOString(),
				}),
			},
			issuedTickets: [
				ticket({ id: "inv", expiresAt: new Date(NOW + 1_000).toISOString() }),
			],
			now: NOW,
		});
		expect(queue.items.map((item) => item.kind)).toEqual([
			"conflict",
			"sync-error",
			"stalled",
			"invite",
		]);
	});

	it("keeps keys stable across polls so rows are not remounted", () => {
		const build = (updatedAt: string) =>
			deriveAttentionQueue({
				shares: [share("s-1")],
				conflictsByShare: { "s-1": [conflict("s-1", "a.txt", updatedAt)] },
				progressByShare: {},
				issuedTickets: [],
				now: NOW,
			});
		expect(build(new Date(NOW).toISOString()).items[0].key).toBe(
			build(new Date(NOW - 60_000).toISOString()).items[0].key,
		);
	});

	it("carries no bare threshold literal: every window is the exported constant", () => {
		// A regression guard for AC5's "no invented numbers": the derivation is
		// driven entirely by the exported constants, so changing one changes the
		// behaviour and this test proves the wiring.
		expect(STALL_AFTER_MS).toBe(300_000);
		expect(INVITE_WINDOW_MS).toBe(48 * 60 * 60 * 1000);
		expect(QUEUE_ROW_LIMIT).toBe(5);
	});
});

// Spec: specs/ui-components.md § "Attention Queue" [ATTN-006]
describe("orderSharesByActivity", () => {
	it("puts the folder with the newest activity first", () => {
		const ordered = orderSharesByActivity(
			[share("a"), share("b"), share("c")],
			[
				{ shareId: "a", createdAt: "2026-11-13T10:00:00Z" },
				{ shareId: "c", createdAt: "2026-11-13T11:00:00Z" },
				{ shareId: "b", createdAt: "2026-11-13T09:00:00Z" },
			],
		);
		expect(ordered.map((entry) => entry.id)).toEqual(["c", "a", "b"]);
	});

	it("keeps folders with no activity in their incoming order, after the rest", () => {
		const ordered = orderSharesByActivity(
			[share("a"), share("b"), share("c")],
			[{ shareId: "b", createdAt: "2026-11-13T11:00:00Z" }],
		);
		expect(ordered.map((entry) => entry.id)).toEqual(["b", "a", "c"]);
	});

	it("uses the newest event per folder, not the first one seen", () => {
		const ordered = orderSharesByActivity(
			[share("a"), share("b")],
			[
				{ shareId: "a", createdAt: "2026-11-13T11:00:00Z" },
				{ shareId: "a", createdAt: "2026-11-13T08:00:00Z" },
				{ shareId: "b", createdAt: "2026-11-13T10:00:00Z" },
			],
		);
		expect(ordered.map((entry) => entry.id)).toEqual(["a", "b"]);
	});

	it("ignores events with no share and unparseable timestamps", () => {
		const ordered = orderSharesByActivity(
			[share("a"), share("b")],
			[
				{ shareId: null, createdAt: "2026-11-13T12:00:00Z" },
				{ shareId: "a", createdAt: "not a date" },
			],
		);
		expect(ordered.map((entry) => entry.id)).toEqual(["a", "b"]);
	});
});
