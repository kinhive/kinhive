import { effect, track } from "ripple";
import type { ActivityEvent } from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { startPolling } from "../utils/polling.mts";

export function useActivity() {
  const activity = track<ActivityEvent[]>([]);
  const activityError = track<string | null>(null);

  async function refreshActivity() {
    try {
      const data = await apiDataClient.listActivity();
      activity.value = data;
      activityError.value = null;
    } catch (e) {
      activityError.value = (e as Error).message;
    }
  }

  effect(() => {
    return startPolling(refreshActivity, 5000);
  });

  return {
    get activity() {
      return activity.value;
    },
    get activityError() {
      return activityError.value;
    },
    refreshActivity,
  };
}
