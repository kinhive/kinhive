import { effect, track } from "ripple";
import type { NodeInfo } from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { startPolling } from "../utils/polling.mts";

/** Node info plus, unless `poll: false`, the 8 s node poll. */
export function useNodeInfo(options: { poll?: boolean } = {}) {
  const poll = options.poll ?? true;
  const nodeInfo = track<NodeInfo | null>(null);
  const nodeInfoError = track<string | null>(null);

  async function refreshNodeInfo() {
    try {
      const info = await apiDataClient.getNodeInfo();
      nodeInfo.value = info;
      nodeInfoError.value = null;
    } catch (e) {
      nodeInfoError.value = (e as Error).message;
    }
  }

  effect(() => {
    if (!poll) return;
    return startPolling(refreshNodeInfo, 8000);
  });

  return {
    get nodeInfo() {
      return nodeInfo.value;
    },
    get nodeInfoError() {
      return nodeInfoError.value;
    },
    refreshNodeInfo,
  };
}
