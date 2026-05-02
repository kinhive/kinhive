import { track, effect } from "ripple";
import { apiDataClient } from "../api-data.mts";
import type { Share } from "../api-contracts.mts";
import { startPolling } from "../utils/polling.mts";

export function useShares() {
  const shares = track<Share[]>([]);
  const lastError = track<string | null>(null);

  async function refreshShares() {
    try {
      const data = await apiDataClient.listShares();
      shares.value = data;
      lastError.value = null;
    } catch (e) {
      console.error("Failed to fetch shares", e);
      lastError.value = (e as Error).message;
    }
  }

  async function createShare(name: string, rootPath?: string) {
    try {
      const created = await apiDataClient.createShare(
        { name, rootPath: rootPath || undefined },
      );
      await refreshShares();
      return created;
    } catch (e) {
      console.error("Failed to create share", e);
      lastError.value = (e as Error).message;
      throw e;
    }
  }

  async function joinShare(ticketInput: string, rootPath?: string) {
    try {
      const [ticket, entitlementId] = ticketInput.split("#", 2);
      const joined = await apiDataClient.joinShare(
        { ticket, entitlementId, rootPath: rootPath || undefined },
      );
      await refreshShares();
      return joined;
    } catch (e) {
      console.error("Failed to join share", e);
      lastError.value = (e as Error).message;
      throw e;
    }
  }

  async function removeShare(shareId: string) {
    try {
      await apiDataClient.removeShare({ shareId });
      await refreshShares();
    } catch (e) {
      console.error("Failed to remove share", e);
      lastError.value = (e as Error).message;
      throw e;
    }
  }

  effect(() => {
    return startPolling(refreshShares, 5000);
  });

  return {
    get shares() {
      return shares.value;
    },
    get lastError() {
      return lastError.value;
    },
    refreshShares,
    createShare,
    joinShare,
    removeShare,
  };
}
