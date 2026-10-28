import { ShareCard } from "./ShareCard.tsrx";
import { track, effect } from "ripple";
import type { Share } from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { t, tf } from "../i18n/index.mts";

export component ShareList(&{
  shares,
  lastError,
  onSelectShare,
}: {
  shares: Share[];
  lastError: string | null;
  onSelectShare: (shareId: string) => void;
}) {
  let &[conflictCounts] = track<Record<string, number>>({});

  async function loadConflictCounts() {
    const counts: Record<string, number> = {};
    const results = await Promise.allSettled(
      shares.map(async (s) => {
        const conflicts = await apiDataClient.listShareConflicts(s.id);
        return { id: s.id, count: conflicts.length };
      }),
    );
    results.forEach((r) => {
      if (r.status === "fulfilled" && r.value.count > 0) {
        counts[r.value.id] = r.value.count;
      }
    });
    conflictCounts = counts;
  }

  effect(() => {
    if (shares.length > 0) {
      loadConflictCounts();
    }
  });

  <div class="grid grid-cols-1 gap-4">
    if (shares.length === 0 && (!lastError || lastError === "null")) {
      <div
        class="empty-state py-20 flex flex-col items-center justify-center gap-4 text-center"
      >
        <div class="text-5xl opacity-30 text-(--color-text-secondary)">"+"</div>
        <div class="text-xl text-(--color-text-heading) font-medium">
          {t("list.emptyTitle")}
        </div>
        <div class="text-sm text-(--color-text-secondary) max-w-md">
          {tf("list.emptyBody", { invite: t("folder.invite") })}
        </div>
      </div>
    } else {
      for (const s of shares; key s.id) {
        <ShareCard
          share={s}
          conflictCount={conflictCounts[s.id]}
          onViewDetails={() => {
            onSelectShare(s.id);
          }}
        />
      }
    }
  </div>
}
