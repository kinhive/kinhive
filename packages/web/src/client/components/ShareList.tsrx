import { ShareCard } from "./ShareCard.tsrx";
import { track, effect } from "ripple";
import type { Share } from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { t, tf } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";

export function ShareList({
  shares,
  lastError,
  onSelectShare,
}: {
  shares: Reactive<Share[]>;
  lastError: Reactive<string | null>;
  onSelectShare: (shareId: string) => void;
}) @{
  const conflictCounts = track<Record<string, number>>({});

  async function loadConflictCounts() {
    const counts: Record<string, number> = {};
    const results = await Promise.allSettled(
      read(shares).map(async (s) => {
        const conflicts = await apiDataClient.listShareConflicts(s.id);
        return { id: s.id, count: conflicts.length };
      }),
    );
    results.forEach((r) => {
      if (r.status === "fulfilled" && r.value.count > 0) {
        counts[r.value.id] = r.value.count;
      }
    });
    conflictCounts.value = counts;
  }

  effect(() => {
    if (read(shares).length > 0) {
      loadConflictCounts();
    }
  });

  <div class="grid grid-cols-1 gap-4">
    @if (
      read(shares).length === 0 &&
      (!read(lastError) || read(lastError) === "null")
    ) {
      <div class="empty-state py-20 flex flex-col items-center justify-center gap-4 text-center">
        <div class="text-5xl opacity-30 text-(--color-text-secondary)">"+"</div>
        <div class="text-xl text-(--color-text-heading) font-medium">
          {t("list.emptyTitle")}
        </div>
        <div class="text-sm text-(--color-text-secondary) max-w-md">
          {tf("list.emptyBody", { invite: t("folder.invite") })}
        </div>
      </div>
    } @else {
      @for (const s of read(shares); key s.id) {
        <ShareCard
          share={track(() => s)}
          conflictCount={track(() => conflictCounts.value[s.id])}
          onViewDetails={() => {
            onSelectShare(s.id);
          }}
        />
      }
    }
  </div>
}
