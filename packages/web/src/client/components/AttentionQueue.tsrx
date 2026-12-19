import type {
  AttentionItem,
  AttentionQueue as Queue,
} from "../home/attentionQueue.mts";
import { t, tf } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";

/**
 * What needs attention, above the folder list.
 *
 * Renders nothing at all when the queue is empty: no box, no "all good" card.
 * Each row names the folder and offers the one action that resolves it, and the
 * live region speaks only when the count changes.
 */
function title(item: AttentionItem): string {
  switch (item.kind) {
    case "conflict":
      return `${item.count} ${
        item.count === 1 ? t("conflict.one") : t("conflict.many")
      }`;
    case "sync-error":
      return t("attention.syncError");
    case "stalled":
      return t("attention.stalled");
    default:
      return tf("attention.invite", {
        date: new Date(item.at).toLocaleDateString(),
      });
  }
}

function actionLabel(item: AttentionItem): string {
  switch (item.action) {
    case "resolve":
      return t("attention.resolve");
    case "inspect":
      return t("attention.inspect");
    default:
      return t("attention.show");
  }
}

function folderLine(item: AttentionItem): string {
  return tf("attention.folder", { name: item.shareName });
}

function summaryLine(total: number): string {
  return tf("attention.summary", { count: total });
}

function overflowLine(overflow: number): string {
  return tf("attention.more", { count: overflow });
}

export function AttentionQueue({
  queue,
  onOpenFolder,
  onShowInvites,
}: {
  queue: Reactive<Queue>;
  onOpenFolder: (shareId: string) => void;
  onShowInvites: () => void;
}) @{
  function run(item: AttentionItem) {
    if (item.action === "show") {
      onShowInvites();
      return;
    }
    if (item.shareId) onOpenFolder(item.shareId);
  }

  @if (read(queue).total > 0) {
    <section
      class="panel p-4 md:p-5 space-y-3"
      aria-labelledby="attention-heading"
      data-testid="AttentionQueue"
    >
      <div class="flex items-center justify-between gap-3">
        <h2
          id="attention-heading"
          class="text-lg font-semibold text-(--color-text-heading)"
        >
          {t("attention.title")}
        </h2>
        <span
          class="text-xs text-(--color-text-muted) tabular-nums"
          role="status"
          aria-live="polite"
          data-testid="AttentionCount"
        >
          {summaryLine(read(queue).total)}
        </span>
      </div>

      <ul class="space-y-2">
        @for (const item of read(queue).items; key item.key) {
          <li
            class="action-row flex-wrap sm:flex-nowrap gap-2"
            data-kind={item.kind}
          >
            <div class="min-w-0 flex-1">
              <p class="text-sm font-semibold text-(--color-text-heading)">
                {title(item)}
              </p>
              <p class="text-xs text-(--color-text-muted) wrap-anywhere">
                {folderLine(item)}
              </p>
              @if (item.detail) {
                <p class="text-xs text-(--color-text-secondary) wrap-anywhere mt-1">
                  {item.detail}
                </p>
              }
            </div>
            <button
              type="button"
              class="action-secondary w-full sm:w-auto"
              onClick={() => run(item)}
            >
              {actionLabel(item)}
            </button>
          </li>
        }
      </ul>

      @if (read(queue).overflow > 0) {
        <p class="text-xs text-(--color-text-muted)">
          {overflowLine(read(queue).overflow)}
        </p>
      }
    </section>
  }
}
