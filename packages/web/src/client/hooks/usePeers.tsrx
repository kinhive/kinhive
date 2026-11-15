import { effect, track } from "ripple";
import type { PeerSession } from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { startPolling } from "../utils/polling.mts";

/** Peers plus, unless `poll: false`, the 8 s peer poll. */
export function usePeers(options: { poll?: boolean } = {}) {
  const poll = options.poll ?? true;
  const peers = track<PeerSession[]>([]);
  const peersLoading = track(true);
  const peersError = track<string | null>(null);

  async function refreshPeers() {
    try {
      const data = await apiDataClient.listPeers();
      peers.value = data;
      peersError.value = null;
    } catch (e) {
      peersError.value = (e as Error).message;
    } finally {
      peersLoading.value = false;
    }
  }

  async function revokePeer(peerId: string) {
    try {
      await apiDataClient.revokePeer(peerId);
      await refreshPeers();
    } catch (e) {
      peersError.value = (e as Error).message;
    }
  }

  async function renamePeer(peerId: string, label: string | null) {
    await apiDataClient.labelPeer({ peerId, label });
    await refreshPeers();
  }

  effect(() => {
    if (!poll) return;
    return startPolling(refreshPeers, 8000);
  });

  return {
    get peers() {
      return peers.value;
    },
    get peersLoading() {
      return peersLoading.value;
    },
    get peersError() {
      return peersError.value;
    },
    refreshPeers,
    revokePeer,
    renamePeer,
  };
}
