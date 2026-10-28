import type { ActivityEvent } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
import { formatTelemetryLabel } from "../utils/telemetry.mts";

export component ActivityStream(&{
  activity,
  activityError,
}: {
  activity: ActivityEvent[];
  activityError: string | null;
}) {
  <aside
    class="panel p-4 space-y-3 xl:h-[calc(100vh-172px)] xl:overflow-y-auto"
  >
    <h2 class="text-sm uppercase tracking-[0.15em] text-(--color-text-label)">
      {t("activity.title")}
    </h2>
    if (activityError) {
      <p class="text-sm text-rose-700">{activityError}</p>
    } else if (activity.length === 0) {
      <p class="text-sm text-(--color-text-muted)">
        {t("activity.empty")}
      </p>
    } else {
      for (const event of activity.slice(0, 8); key event.id) {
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
