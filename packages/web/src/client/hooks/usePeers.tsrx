import { effect, track } from "ripple";
import type { PeerSession, PeerTrustSummary } from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { startPolling } from "../utils/polling.mts";

/** Peers plus, unless `poll: false`, the 8 s peer poll. */
export function usePeers(options: { poll?: boolean } = {}) {
  const poll = options.poll ?? true;
  const peers = track<PeerSession[]>([]);
  const peersLoading = track(true);
  const peersError = track<string | null>(null);
  const trustPeers = track<PeerTrustSummary[]>([]);
  const trustPeersError = track<string | null>(null);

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

  async function refreshTrustPeers() {
    try {
      trustPeers.value = await apiDataClient.listPeerTrust();
      trustPeersError.value = null;
    } catch (e) {
      trustPeersError.value = (e as Error).message;
    }
  }

  async function setNewSpaceDefault(peerId: string, include: boolean) {
    await apiDataClient.setNewSpaceDefault({
      granteeNodeId: peerId,
      includeInNewSpaces: include,
    });
    await refreshTrustPeers();
  }

  async function revokeTrustBundle(peerId: string, bundleId: string) {
    await apiDataClient.revokeTrust({ granteeNodeId: peerId, bundleId });
    await refreshTrustPeers();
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
    get trustPeers() {
      return trustPeers.value;
    },
    get trustPeersError() {
      return trustPeersError.value;
    },
    refreshPeers,
    refreshTrustPeers,
    revokePeer,
    renamePeer,
    setNewSpaceDefault,
    revokeTrustBundle,
  };
}
