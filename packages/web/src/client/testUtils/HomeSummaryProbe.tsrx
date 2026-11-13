import {
  useHomeSummary,
  type HomeSummary,
} from "../home/homeSummaryStore.tsrx";

/**
 * Test-only mount point for `useHomeSummary`.
 *
 * The store registers its polls through `effect`, which requires an active
 * component context; a plain unit test cannot call the hook directly. Mounting
 * this component gives the store that context and hands the live summary back
 * through the module-level slot, so a test drives the same code the app runs.
 */

let current: HomeSummary | null = null;

export function probeSummary(): HomeSummary {
  if (!current) throw new Error("HomeSummaryProbe is not mounted");
  return current;
}

export function clearSummaryProbe(): void {
  current = null;
}

export component HomeSummaryProbe() {
  const &{
    shares,
    orderedShares,
    sharesError,
    nodeInfo,
    nodeInfoError,
    activity,
    activityError,
    peers,
    peersLoading,
    peersError,
    issuedTickets,
    joinedTickets,
    ticketsError,
    peersByShare,
    conflictsByShare,
    progressByShare,
    queue,
    lastSyncedAt,
    degraded,
    refresh,
    refreshPeers,
    setActive,
  } = useHomeSummary();

  current = {
    get shares() {
      return shares;
    },
    get orderedShares() {
      return orderedShares;
    },
    get sharesError() {
      return sharesError;
    },
    get nodeInfo() {
      return nodeInfo;
    },
    get nodeInfoError() {
      return nodeInfoError;
    },
    get activity() {
      return activity;
    },
    get activityError() {
      return activityError;
    },
    get peers() {
      return peers;
    },
    get peersLoading() {
      return peersLoading;
    },
    get peersError() {
      return peersError;
    },
    get issuedTickets() {
      return issuedTickets;
    },
    get joinedTickets() {
      return joinedTickets;
    },
    get ticketsError() {
      return ticketsError;
    },
    get peersByShare() {
      return peersByShare;
    },
    get conflictsByShare() {
      return conflictsByShare;
    },
    get progressByShare() {
      return progressByShare;
    },
    get queue() {
      return queue;
    },
    get lastSyncedAt() {
      return lastSyncedAt;
    },
    get degraded() {
      return degraded;
    },
    refresh,
    refreshPeers,
    setActive,
  };

  <span data-testid="HomeSummaryProbe" />
}
