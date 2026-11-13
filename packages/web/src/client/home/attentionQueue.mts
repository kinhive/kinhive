import type {
	IssuedTicket,
	Share,
	SyncConflictRecord,
	SyncProgress,
} from "../api-contracts.mts";

/**
 * Derivation for the home page's attention queue.
 *
 * The queue answers "does anything need me?" and stays empty when nothing
 * does. Every threshold below is fixed by a spec section, not chosen here:
 * `specs/personas.md` § "Attention Queue Thresholds" for the invite window and
 * the row cap, `specs/sync-reconciliation.md` § "Watcher Restoration on Startup"
 * for the stall ceiling.
 */

/**
 * A snapshot older than this while the phase is still running is a stall the
 * backend has already tried to heal: the sync supervisor rebuilds a round that
 * reports no finished exchange within 15 s, and that rebuild backoff doubles to
 * a 300 s cap (`specs/sync-reconciliation.md` § "Watcher Restoration on
 * Startup"). Past the ceiling, the recovery has been attempted and given up.
 */
export const STALL_AFTER_MS = 300_000;

/**
 * An invite enters the queue when it expires within this window
 * (`specs/personas.md` § "Attention Queue Thresholds": "an invite enters it
 * when it expires within 48 hours").
 */
export const INVITE_WINDOW_MS = 48 * 60 * 60 * 1000;

/** The queue shows at most this many rows, then `+N`
 * (`specs/personas.md` § "Attention Queue Thresholds"). */
export const QUEUE_ROW_LIMIT = 5;

/**
 * Phases that end a sync cycle. A snapshot in one of these is not stalled: it
 * either finished or failed, and `error` has its own row.
 */
const TERMINAL_PHASES = new Set(["completed", "error"]);

export type AttentionKind = "conflict" | "sync-error" | "stalled" | "invite";

export type AttentionAction = "resolve" | "inspect" | "show";

export interface AttentionItem {
	/** Stable across polls so the list can be keyed without remounting rows. */
	key: string;
	kind: AttentionKind;
	/** Folder the item belongs to; `null` for an invite with no folder. */
	shareId: string | null;
	shareName: string;
	/** Row count behind the item (conflicts), `0` when not a count. */
	count: number;
	/** Backend-provided detail for a sync error; empty otherwise. */
	detail: string;
	action: AttentionAction;
	/** Epoch milliseconds used for ordering; the newest cause wins. */
	at: number;
}

export interface AttentionQueue {
	items: AttentionItem[];
	/** Rows beyond the cap, rendered as `+N`. */
	overflow: number;
	/** Total items before the cap; this is what the live region announces. */
	total: number;
}

export interface AttentionInput {
	shares: readonly Share[];
	conflictsByShare: Readonly<Record<string, readonly SyncConflictRecord[]>>;
	progressByShare: Readonly<Record<string, SyncProgress | null>>;
	issuedTickets: readonly IssuedTicket[];
	now: number;
}

function shareName(share: Share | undefined, shareId: string): string {
	return share?.name || shareId;
}

function parseTime(value: string | null | undefined): number | null {
	if (!value) return null;
	const parsed = Date.parse(value);
	return Number.isNaN(parsed) ? null : parsed;
}

/**
 * One row per folder with a conflict count, one per folder whose sync is in an
 * error state, one per folder whose sync stopped advancing, and one per invite
 * that is about to expire.
 */
export function deriveAttentionQueue(input: AttentionInput): AttentionQueue {
	const byId = new Map(input.shares.map((share) => [share.id, share]));
	const items: AttentionItem[] = [];

	for (const share of input.shares) {
		const conflicts = input.conflictsByShare[share.id] ?? [];
		if (conflicts.length > 0) {
			const latest = conflicts.reduce(
				(newest, conflict) =>
					Math.max(newest, parseTime(conflict.updatedAt) ?? 0),
				0,
			);
			items.push({
				key: `conflict:${share.id}`,
				kind: "conflict",
				shareId: share.id,
				shareName: shareName(share, share.id),
				count: conflicts.length,
				detail: "",
				action: "resolve",
				at: latest,
			});
		}

		const progress = input.progressByShare[share.id];
		if (!progress) continue;

		const updatedAt = parseTime(progress.updatedAt) ?? 0;
		if (progress.isError) {
			items.push({
				key: `sync-error:${share.id}`,
				kind: "sync-error",
				shareId: share.id,
				shareName: shareName(share, share.id),
				count: 0,
				detail: progress.message,
				action: "inspect",
				at: updatedAt,
			});
			continue;
		}

		if (
			!TERMINAL_PHASES.has(progress.phase) &&
			input.now - updatedAt > STALL_AFTER_MS
		) {
			items.push({
				key: `stalled:${share.id}`,
				kind: "stalled",
				shareId: share.id,
				shareName: shareName(share, share.id),
				count: 0,
				detail: progress.message,
				action: "inspect",
				at: updatedAt,
			});
		}
	}

	for (const ticket of input.issuedTickets) {
		if (ticket.status !== "pending" && ticket.status !== "claimed") continue;
		const expiresAt = parseTime(ticket.expiresAt);
		if (expiresAt === null) continue;
		const remaining = expiresAt - input.now;
		if (remaining > INVITE_WINDOW_MS) continue;
		items.push({
			key: `invite:${ticket.id}`,
			kind: "invite",
			shareId: ticket.shareId,
			shareName: shareName(byId.get(ticket.shareId), ticket.shareId),
			count: 0,
			detail: "",
			action: "show",
			at: expiresAt,
		});
	}

	// Conflicts first (the only item that blocks a file), then sync errors, then
	// stalls, then invites; newest cause first inside one kind.
	const rank: Record<AttentionKind, number> = {
		conflict: 0,
		"sync-error": 1,
		stalled: 2,
		invite: 3,
	};
	items.sort(
		(a, b) =>
			rank[a.kind] - rank[b.kind] || b.at - a.at || a.key.localeCompare(b.key),
	);

	return {
		items: items.slice(0, QUEUE_ROW_LIMIT),
		overflow: Math.max(0, items.length - QUEUE_ROW_LIMIT),
		total: items.length,
	};
}

/**
 * Row order for the folder list and the network table: the folder whose latest
 * activity is newest comes first, folders with no activity keep their incoming
 * order after the rest.
 */
export function orderSharesByActivity(
	shares: readonly Share[],
	activity: readonly { shareId?: string | null; createdAt: string }[],
): Share[] {
	const latest = new Map<string, number>();
	for (const event of activity) {
		if (!event.shareId) continue;
		const at = parseTime(event.createdAt);
		if (at === null) continue;
		const seen = latest.get(event.shareId);
		if (seen === undefined || at > seen) latest.set(event.shareId, at);
	}

	return shares
		.map((share, index) => ({
			share,
			index,
			at: latest.get(share.id) ?? Number.NEGATIVE_INFINITY,
		}))
		.sort((a, b) => {
			if (a.at === b.at) return a.index - b.index;
			return b.at - a.at;
		})
		.map((entry) => entry.share);
}
