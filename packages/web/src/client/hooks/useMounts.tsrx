import { effect, track } from "ripple";
import type { MountInfo } from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { startPolling } from "../utils/polling.mts";

export function useMounts() {
  const mounts = track<MountInfo[]>([]);
  const mountsLoading = track(true);
  const mountsError = track<string | null>(null);

  async function refreshMounts() {
    try {
      const data = await apiDataClient.listMounts();
      mounts.value = data;
      mountsError.value = null;
    } catch (e) {
      mountsError.value = (e as Error).message;
    } finally {
      mountsLoading.value = false;
    }
  }

  effect(() => {
    return startPolling(refreshMounts, 15000);
  });

  return {
    get mounts() {
      return mounts.value;
    },
    get mountsLoading() {
      return mountsLoading.value;
    },
    get mountsError() {
      return mountsError.value;
    },
    refreshMounts,
  };
}
