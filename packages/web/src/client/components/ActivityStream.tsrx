import type { ActivityEvent } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
import { formatTelemetryLabel } from "../utils/telemetry.mts";
import { read, type Reactive } from "../utils/reactive.mts";

export function ActivityStream({
  activity,
  activityError,
}: {
  activity: Reactive<ActivityEvent[]>;
  activityError: Reactive<string | null>;
}) @{
  <aside class="panel p-4 space-y-3 xl:h-[calc(100vh-172px)] xl:overflow-y-auto">
    <h2 class="text-sm uppercase tracking-[0.15em] text-(--color-text-label)">
      {t("activity.title")}
    </h2>
    @if (read(activityError)) {
      <p class="text-sm text-rose-700">{read(activityError)}</p>
    } @else if (read(activity).length === 0) {
      <p class="text-sm text-(--color-text-muted)">{t("activity.empty")}</p>
    } @else {
      @for (const event of read(activity).slice(0, 8); key event.id) {
        <div class="activity-item">
          <p class="activity-title">{formatTelemetryLabel(event.kind)}</p>
          <p class="activity-copy break-all">{event.message}</p>
          <p class="text-[11px] text-(--color-text-muted) mt-1">
            {new Date(event.createdAt).toLocaleTimeString()}
          </p>
        </div>
      }
    }
  </aside>
}
