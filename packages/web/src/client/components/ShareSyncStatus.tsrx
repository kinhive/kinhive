import type { SyncProgress } from "../api-contracts.mts";

function phaseLabel(phase: string): string {
  switch (phase) {
    case "discovering-local-state":
      return "Scanning local files...";
    case "fetching-manifest":
      return "Fetching file list from peer...";
    case "applying-plan":
      return "Applying changes...";
    case "completed":
      return "Sync complete";
    case "error":
      return "Sync error";
    default:
      return phase;
  }
}

function progressPct(p: SyncProgress): number | null {
  if (p.totalItems != null && p.totalItems > 0) {
    return Math.round((p.processedItems / p.totalItems) * 100);
  }
  return null;
}

export component ShareSyncStatus(&{
  progress,
}: {
  progress: SyncProgress | null;
}) {
  if (progress) {
    const pct = progressPct(progress);
    const stateClass =
      progress.isError
        ? "border-red-500/20 bg-red-500/5"
        : progress.phase === "completed"
          ? "border-emerald-500/20 bg-emerald-500/5"
          : "border-white/10 bg-black/20";

    <div class={`border rounded-xl p-4 space-y-2 text-sm ${stateClass}`}>
      <div class="flex items-center justify-between gap-4">
        <span
          class={`font-medium ${
            progress.isError
              ? "text-red-300"
              : progress.phase === "completed"
                ? "text-emerald-300"
                : "text-zinc-300"
          }`}
        >
          {phaseLabel(progress.phase)}
        </span>
        if (progress.totalItems != null) {
          <span class="text-zinc-500 text-xs tabular-nums">
            {`${progress.processedItems}/${progress.totalItems}`}
          </span>
        } else if (progress.processedItems > 0) {
          <span class="text-zinc-500 text-xs tabular-nums">
            {`${progress.processedItems} items`}
          </span>
        }
      </div>
      if (pct != null) {
        <div class="w-full bg-white/5 rounded-full h-1.5 overflow-hidden">
          <div
            class={`h-full rounded-full transition-all ${
              progress.isError
                ? "bg-red-500"
                : progress.phase === "completed"
                  ? "bg-emerald-500"
                  : "bg-blue-500"
            }`}
            style={`width: ${pct}%`}
          />
        </div>
      }
      if (progress.message) {
        <div class="text-zinc-500 text-xs">{progress.message}</div>
      }
    </div>
  }
}
