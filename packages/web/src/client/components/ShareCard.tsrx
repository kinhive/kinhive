import type { Share } from "../api-contracts.mts";
import { track } from "ripple";
import { t } from "../i18n/index.mts";
import { shortId } from "../utils/formatters.mts";
import { read, type Reactive } from "../utils/reactive.mts";

export function ShareCard({
  share,
  conflictCount,
  onViewDetails,
}: {
  share: Reactive<Share>;
  conflictCount?: Reactive<number | undefined>;
  onViewDetails: () => void;
}) @{
  const copiedId = track(false);

  function count(): number {
    return read(conflictCount) ?? 0;
  }

  async function copyShareId() {
    try {
      await navigator.clipboard.writeText(read(share).id);
      copiedId.value = true;
      setTimeout(() => {
        copiedId.value = false;
      }, 2000);
    } catch (e) {
      console.error("Failed to copy", e);
    }
  }
  <div
    class="group min-w-0 rounded-2xl border border-(--color-border-strong) bg-(--color-row-bg) p-4 transition-all duration-200 hover:shadow-(--shadow-card-hover) cursor-pointer"
    onClick={onViewDetails}
  >
    <div class="flex flex-col md:flex-row gap-4 items-start md:items-center">
      <div class="flex-1 min-w-0 w-full">
        <div class="flex items-center gap-3 mb-1.5">
          <h3
            class="text-lg font-semibold text-(--color-text-heading) leading-snug truncate"
            title={read(share).name || t("card.unnamed")}
          >
            {read(share).name || t("card.unnamed")}
          </h3>
          <div class="flex gap-2 shrink-0">
            <span
              class={`px-2 py-0.5 rounded text-[10px] font-bold border ${
                read(share).capability === "Write"
                  ? "bg-(--color-success-bg) text-(--color-success) border-(--color-success-border)"
                  : "bg-(--color-secondary-bg) text-(--color-text-nav) border-(--color-border-strong)"
              }`}
            >
              {read(share).capability === "Write"
                ? t("access.edit")
                : t("access.view")}
            </span>
            @if (count() > 0) {
              <span
                class="px-2 py-0.5 rounded text-[10px] font-bold border bg-(--color-danger-bg) text-(--color-danger) border-(--color-danger-border)"
                title={`${count()} ${
                  count() === 1 ? t("conflict.one") : t("conflict.many")
                }`}
              >
                {`${count()} ${
                  count() === 1 ? t("conflict.one") : t("conflict.many")
                }`}
              </span>
            }
          </div>
        </div>

        @if (read(share).rootPath) {
          <p class="text-xs text-(--color-text-muted) wrap-anywhere mb-2">
            {`${t("card.root")} ${read(share).rootPath}`}
          </p>
        }

        <div class="flex items-center gap-2 min-w-0 mb-2">
          <code class="mono-truncate text-xs text-(--color-text-muted)">
            {shortId(read(share).id)}
          </code>
          <button
            class="btn btn-ghost text-xs"
            onClick={(e) => {
              e.stopPropagation();
              copyShareId();
            }}
          >
            {copiedId.value ? t("details.copied") : t("details.copyId")}
          </button>
        </div>
      </div>
      <div class="flex gap-2 w-full md:w-auto shrink-0">
        <button
          class="action-primary flex-1 md:flex-none"
          onClick={(e) => {
            e.stopPropagation();
            onViewDetails();
          }}
        >
          {t("folder.invite")}
        </button>
        <button
          class="action-secondary flex-1 md:flex-none"
          onClick={(e) => {
            e.stopPropagation();
            onViewDetails();
          }}
        >
          {t("folder.details")}
        </button>
      </div>
    </div>
  </div>
}
