import type { SyncProgress } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";

function phaseLabel(phase: string): string {
  switch (phase) {
    case "discovering-local-state":
      return t("sync.phase.discovering");
    case "fetching-manifest":
      return t("sync.phase.fetching");
    case "applying-plan":
      return t("sync.phase.applying");
    case "completed":
      return t("sync.complete");
    case "error":
      return t("sync.error");
    default:
      return phase
        .split("-")
        .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
        .join(" ");
  }
}

function statusLabel(progress: SyncProgress): string {
  if (progress.isError) return t("sync.needsAttention");
  if (progress.phase === "completed") return t("sync.upToDate");
  return t("sync.syncing");
}

function progressPct(p: SyncProgress): number | null {
  if (p.totalItems != null && p.totalItems > 0) {
    return Math.round((p.processedItems / p.totalItems) * 100);
  }
  return null;
}

function stateClass(progress: SyncProgress): string {
  return progress.isError
    ? "border-(--color-danger-border) bg-(--color-danger-bg)"
    : progress.phase === "completed"
      ? "border-(--color-success-border) bg-(--color-success-bg)"
      : "border-(--color-modal-divider) bg-(--color-modal-subtle)";
}

export function ShareSyncStatus({
  progress,
}: {
  progress: Reactive<SyncProgress | null>;
}) @{
  function p(): SyncProgress | null {
    return read(progress);
  }

  <>
    @if (p()) {
      <div
        class={`border rounded-xl p-4 space-y-2 text-sm ${stateClass(p()!)}`}
      >
        <div class="flex items-center justify-between gap-4">
          <div>
            <div class="flex items-center gap-2">
              <span
                class={`inline-flex w-2.5 h-2.5 rounded-full ${
                  p()!.isError
                    ? "bg-(--color-danger)"
                    : p()!.phase === "completed"
                      ? "bg-(--color-success)"
                      : "bg-(--color-accent)"
                }`}
              />
              <span
                class={`font-semibold ${
                  p()!.isError
                    ? "text-(--color-danger)"
                    : p()!.phase === "completed"
                      ? "text-(--color-success)"
                      : "text-(--color-text-primary)"
                }`}
              >
                {statusLabel(p()!)}
              </span>
            </div>
            <p class="text-xs text-(--color-text-secondary) mt-1">
              {phaseLabel(p()!.phase)}
            </p>
          </div>
          @if (p()!.totalItems != null) {
            <span class="text-(--color-text-secondary) text-xs tabular-nums">
              {`${p()!.processedItems}/${p()!.totalItems}`}
            </span>
          } @else if (p()!.processedItems > 0) {
            <span class="text-(--color-text-secondary) text-xs tabular-nums">
              {`${p()!.processedItems} ${t("sync.items")}`}
            </span>
          }
        </div>
        @if (progressPct(p()!) != null) {
          <div class="w-full bg-(--color-modal-inset) rounded-full h-1.5 overflow-hidden">
            <div
              class={`h-full rounded-full transition-all ${
                p()!.isError
                  ? "bg-(--color-danger)"
                  : p()!.phase === "completed"
                    ? "bg-(--color-success)"
                    : "bg-(--color-accent)"
              }`}
              style={`width: ${progressPct(p()!)}%`}
            />
          </div>
        }
        @if (p()!.message) {
          <div class="text-(--color-text-secondary) text-xs">
            {p()!.message}
          </div>
        }
      </div>
    }

    <div class="border border-(--color-modal-divider) bg-(--color-modal-subtle) rounded-xl p-4 space-y-1 text-sm">
      <div class="flex items-center gap-2">
        <span class="inline-flex w-2.5 h-2.5 rounded-full bg-(--color-text-muted)" />
        <span class="font-semibold text-(--color-text-primary)">
          {t("sync.waiting")}
        </span>
      </div>
      <p class="text-xs text-(--color-text-secondary)">
        {t("sync.waitingBody")}
      </p>
    </div>
  </>
}
