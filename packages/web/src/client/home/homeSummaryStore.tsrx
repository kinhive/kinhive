import { effect, track } from "ripple";
import type {
  ActivityEvent,
  IssuedTicket,
  JoinedTicket,
  NodeInfo,
  PeerSession,
  Share,
  SharePeer,
  SyncConflictRecord,
  SyncProgress,
} from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { visibilityState } from "../utils/platform.mts";
import { startPolling } from "../utils/polling.mts";
import {
  deriveAttentionQueue,
  orderSharesByActivity,
  type AttentionQueue,
} from "./attentionQueue.mts";

/**
 * The single owner of home-page polling and derivation.
 *
 * Every number the home page and the network view show comes from here, so a
 * later switch to a single overview endpoint touches this file and nothing
 * else.
 *
 * Tiers, and the request budget they produce at 20 folders:
 *
 * - fast, 5 s: node info, peers, activity, folder list — 4 requests (0.8 req/s).
 * - slow, 15 s: issued and joined invites (2), then a bounded folder sweep of
 *   at most `MAX_FOLDERS_PER_TICK` folders, each asking for peers, progress and
 *   conflicts — 18 requests (1.2 req/s).
 *
 * Worst case is therefore about 2.1 req/s, under the ~3 req/s the story bounds.
 *
 * The sweep covers every folder rather than only the rendered rows: the
 * acceptance criterion is that a conflict on ANY folder shows up on the home
 * page, and the home page renders three rows. Rendered folders go first, the
 * rest follow round-robin, so a full pass over 20 folders completes in about
 * six ticks (90 s).
 */

const FAST_INTERVAL_MS = 5000;
const SLOW_INTERVAL_MS = 15000;

/** Folders swept per slow tick; the rendered rows always take the first slots. */
export const MAX_FOLDERS_PER_TICK = 6;

/** Concurrent folder sweeps. */
export const SWEEP_CONCURRENCY = 4;

/** Rows the home page renders, which the sweep always covers first. */
export const HOME_ROW_COUNT = 3;

async function runPool<T>(
  items: readonly T[],
  limit: number,
  worker: (item: T) => Promise<void>,
): Promise<void> {
  let cursor = 0;
  const runners = Array.from(
    {
      length: Math.min(limit, items.length),
    },
    async () => {
      while (cursor < items.length) {
        const item = items[cursor];
        cursor += 1;
        await worker(item);
      }
    },
  );
  await Promise.all(runners);
}

function isHidden(): boolean {
  return visibilityState() === "hidden";
}

export interface HomeSummary {
  shares: Share[];
  orderedShares: Share[];
  sharesError: string | null;
  nodeInfo: NodeInfo | null;
  nodeInfoError: string | null;
  activity: ActivityEvent[];
  activityError: string | null;
  peers: PeerSession[];
  peersLoading: boolean;
  peersError: string | null;
  issuedTickets: IssuedTicket[];
  joinedTickets: JoinedTicket[];
  ticketsError: string | null;
  peersByShare: Readonly<Record<string, SharePeer[]>>;
  conflictsByShare: Readonly<Record<string, SyncConflictRecord[]>>;
  progressByShare: Readonly<Record<string, SyncProgress | null>>;
  queue: AttentionQueue;
  /** Epoch milliseconds of the last successful fast tick, `null` before one. */
  lastSyncedAt: number | null;
  /** True while the node itself is unreachable. */
  degraded: boolean;
  refresh: () => Promise<void>;
  /**
   * Re-read the peer list without waiting for the next fast tick. A peer
   * mutation changes the list the tab renders, and the fast poll is paused
   * while the People tab is open, so the mutation has to ask for the re-read.
   */
  refreshPeers: () => Promise<void>;
  setActive: (active: boolean) => void;
}

export function useHomeSummary(): HomeSummary {
  const shares = track<Share[]>([]);
  const sharesError = track<string | null>(null);
  const nodeInfo = track<NodeInfo | null>(null);
  const nodeInfoError = track<string | null>(null);
  const activity = track<ActivityEvent[]>([]);
  const activityError = track<string | null>(null);
  const peers = track<PeerSession[]>([]);
  const peersLoading = track(true);
  const peersError = track<string | null>(null);
  const issuedTickets = track<IssuedTicket[]>([]);
  const joinedTickets = track<JoinedTicket[]>([]);
  const ticketsError = track<string | null>(null);
  const peersByShare = track<Record<string, SharePeer[]>>({});
  const conflictsByShare = track<Record<string, SyncConflictRecord[]>>({});
  const progressByShare = track<Record<string, SyncProgress | null>>({});
  const lastSyncedAt = track<number | null>(null);
  const active = track(true);

  let sweepCursor = 0;

  /**
   * Apply one settled peer read to the tracks the People tab renders. Shared
   * by the fast tick and the post-mutation re-read so both report the same
   * loading and error state.
   */
  function applyPeers(result: PromiseSettledResult<PeerSession[]>): void {
    if (result.status === "fulfilled") {
      peers.value = result.value;
      peersError.value = null;
    } else {
      peersError.value = (result.reason as Error).message;
    }
    peersLoading.value = false;
  }

  /**
   * Re-read the peer list on demand. A revoke changes the list the People tab
   * renders, and the fast poll is paused while that tab is open, so the
   * mutation has to ask for the re-read instead of waiting for a tick that
   * will not come.
   */
  async function refreshPeers(): Promise<void> {
    try {
      applyPeers({
        status: "fulfilled",
        value: await apiDataClient.listPeers(),
      });
    } catch (error) {
      applyPeers({ status: "rejected", reason: error });
    }
  }

  /**
   * Fast tier. Returns `true` when the set of folders changed, which is the
   * signal the polling task uses to sweep immediately instead of waiting a
   * whole slow interval.
   */
  async function refreshFast(): Promise<boolean> {
    const previousIds = shares.value.map((share) => share.id).join(",");
    const [info, peerList, events, shareList] = await Promise.allSettled([
      apiDataClient.getNodeInfo(),
      apiDataClient.listPeers(),
      apiDataClient.listActivity(),
      apiDataClient.listShares(),
    ]);

    if (info.status === "fulfilled") {
      nodeInfo.value = info.value;
      nodeInfoError.value = null;
    } else {
      nodeInfoError.value = (info.reason as Error).message;
    }
    applyPeers(peerList);
    if (events.status === "fulfilled") {
      activity.value = events.value;
      activityError.value = null;
    } else {
      activityError.value = (events.reason as Error).message;
    }
    if (shareList.status === "fulfilled") {
      shares.value = shareList.value;
      sharesError.value = null;
    } else {
      sharesError.value = (shareList.reason as Error).message;
    }

    if (info.status === "fulfilled" || shareList.status === "fulfilled") {
      lastSyncedAt.value = Date.now();
    }

    const currentIds = shares.value.map((share) => share.id).join(",");
    return currentIds !== previousIds && currentIds !== "";
  }

  async function refreshTickets(): Promise<void> {
    const [issued, joined] = await Promise.allSettled([
      apiDataClient.listIssuedTickets(),
      apiDataClient.listJoinedTickets(),
    ]);
    if (issued.status === "fulfilled") issuedTickets.value = issued.value;
    if (joined.status === "fulfilled") joinedTickets.value = joined.value;
    ticketsError.value =
      issued.status === "rejected"
        ? (issued.reason as Error).message
        : joined.status === "rejected"
          ? (joined.reason as Error).message
          : null;
  }

  /**
   * Peers, then progress only when the folder reports a state that has a
   * snapshot worth reading, then conflicts.
   *
   * A share's progress snapshot exists only while it is syncing (SYNC-014), so
   * asking for every folder would 404 on every idle one. `/api/sharePeers`
   * derives its `syncState` from that same snapshot, which makes it the cheap
   * gate: `idle` means no snapshot at all, and `completed` means a snapshot
   * with nothing left to report. Only `syncing` and `error` carry a state the
   * queue can act on. Conflicts are always fetched: they outlive a stopped
   * sync and they are the row that has to reach the home page.
   */
  async function sweepFolder(shareId: string): Promise<void> {
    const [peerResult, conflictResult] = await Promise.allSettled([
      apiDataClient.listSharePeers(shareId),
      apiDataClient.listShareConflicts(shareId),
    ]);

    if (peerResult.status === "fulfilled") {
      peersByShare.value = {
        ...peersByShare.value,
        [shareId]: peerResult.value,
      };
    }
    if (conflictResult.status === "fulfilled") {
      conflictsByShare.value = {
        ...conflictsByShare.value,
        [shareId]: conflictResult.value,
      };
    }

    const actionable =
      peerResult.status === "fulfilled" &&
      peerResult.value.some(
        (peer) => peer.syncState === "syncing" || peer.syncState === "error",
      );
    if (!actionable) return;

    try {
      const progress = await apiDataClient.getShareSyncProgress(shareId);
      progressByShare.value = { ...progressByShare.value, [shareId]: progress };
    } catch {
      // The snapshot went away between the two calls; nothing to report.
      progressByShare.value = { ...progressByShare.value, [shareId]: null };
    }
  }

  function nextSweepBatch(): string[] {
    const ids = Array.from(new Set(shares.value.map((share) => share.id)));
    if (ids.length === 0) {
      sweepCursor = 0;
      return [];
    }

    // The rendered rows first: they are what the user is looking at.
    const head = ids.slice(0, HOME_ROW_COUNT);
    const tail = ids.slice(HOME_ROW_COUNT);
    if (tail.length === 0) {
      sweepCursor = 0;
      return head.slice(0, MAX_FOLDERS_PER_TICK);
    }

    const tailCapacity = Math.max(0, MAX_FOLDERS_PER_TICK - head.length);
    if (tailCapacity === 0) {
      return head.slice(0, MAX_FOLDERS_PER_TICK);
    }

    const start = sweepCursor % tail.length;
    const rotated = [...tail.slice(start), ...tail.slice(0, start)];
    const tailBatch = rotated.slice(0, tailCapacity);
    sweepCursor = (start + tailBatch.length) % tail.length;

    return [...head, ...tailBatch];
  }

  async function refreshSlow(): Promise<void> {
    await refreshTickets();
    const batch = nextSweepBatch();
    await runPool(batch, SWEEP_CONCURRENCY, sweepFolder);
  }

  async function refresh(): Promise<void> {
    await refreshFast();
    await refreshSlow();
  }

  function setActive(next: boolean): void {
    const wasActive = active.value;
    active.value = next;
    if (next && !wasActive) void refresh();
  }

  effect(() => {
    return startPolling(
      async () => {
        if (!active.value || isHidden()) return;
        // A folder appearing or disappearing changes what the queue can
        // report, so the sweep runs now rather than a slow interval later.
        if (await refreshFast()) await refreshSlow();
      },
      FAST_INTERVAL_MS,
      { pauseWhenHidden: false },
    ); // running under automation so a test can observe the pause itself. // The store owns its own visibility gate: the shared poller keeps
  });

  effect(() => {
    return startPolling(
      async () => {
        if (!active.value || isHidden()) return;
        await refreshSlow();
      },
      SLOW_INTERVAL_MS,
      { pauseWhenHidden: false },
    );
  });

  return {
    get shares() {
      return shares.value;
    },
    get orderedShares() {
      return orderSharesByActivity(shares.value, activity.value);
    },
    get sharesError() {
      return sharesError.value;
    },
    get nodeInfo() {
      return nodeInfo.value;
    },
    get nodeInfoError() {
      return nodeInfoError.value;
    },
    get activity() {
      return activity.value;
    },
    get activityError() {
      return activityError.value;
    },
    get peers() {
      return peers.value;
    },
    get peersLoading() {
      return peersLoading.value;
    },
    get peersError() {
      return peersError.value;
    },
    get issuedTickets() {
      return issuedTickets.value;
    },
    get joinedTickets() {
      return joinedTickets.value;
    },
    get ticketsError() {
      return ticketsError.value;
    },
    get peersByShare() {
      return peersByShare.value;
    },
    get conflictsByShare() {
      return conflictsByShare.value;
    },
    get progressByShare() {
      return progressByShare.value;
    },
    get queue() {
      return deriveAttentionQueue({
        shares: shares.value,
        conflictsByShare: conflictsByShare.value,
        progressByShare: progressByShare.value,
        issuedTickets: issuedTickets.value,
        now: Date.now(),
      });
    },
    get lastSyncedAt() {
      return lastSyncedAt.value;
    },
    get degraded() {
      return nodeInfoError.value !== null;
    },
    refresh,
    refreshPeers,
    setActive,
  };
}
