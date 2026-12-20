import { track } from "ripple";
import type {
  ActivityEvent,
  JoinedTicket,
  Share,
  SharePeer,
  SyncProgress,
} from "../api-contracts.mts";
import { t, tf } from "../i18n/index.mts";
import { directionGlyph, summarizeSwarm } from "../home/swarmSummary.mts";
import { read, type Reactive } from "../utils/reactive.mts";
import { SharePeerList } from "./SharePeerList.tsrx";
import { ShareSyncStatus } from "./ShareSyncStatus.tsrx";

/**
 * The Concept A table: one row per folder with its role, devices, direction,
 * sync state and last activity.
 *
 * Columns are limited to what the API actually reports. `SharePeerResponse`
 * carries no byte counters and no rate, so there is no throughput column and
 * none is derived from item counts.
 *
 * Above `md` the rows are a real table; below it each row is a list entry with
 * the same fields, so 390px never scrolls sideways.
 */
export function NetworkView({
  shares,
  joinedTickets,
  activity,
  peersByShare,
  progressByShare,
  onOpenFolder,
}: {
  shares: Reactive<Share[]>;
  joinedTickets: Reactive<JoinedTicket[]>;
  activity: Reactive<ActivityEvent[]>;
  peersByShare: Reactive<Record<string, SharePeer[]>>;
  progressByShare: Reactive<Record<string, SyncProgress | null>>;
  onOpenFolder: (shareId: string) => void;
}) @{
  const expanded = track<Record<string, boolean>>({});

  // Every value below is computed inside the markup through a function call:
  // the compiler wraps a call in a derived, so it re-reads its props when they
  // change. A bare `const x = props.y ? … : …` is evaluated once at setup.
  function roleLabel(shareId: string): string {
    return read(joinedTickets).some((ticket) => ticket.shareId === shareId)
      ? t("network.role.joined")
      : t("network.role.owner");
  }

  function directionText(shareId: string): string {
    const summary = summarizeSwarm(read(peersByShare)[shareId] ?? []);
    if (summary.devices === 0) return t("dir.idle");
    const label =
      summary.direction === "upload"
        ? t("dir.upload")
        : summary.direction === "download"
          ? t("dir.download")
          : summary.direction === "bidirectional"
            ? t("dir.bidirectional")
            : t("dir.idle");
    return `${directionGlyph(summary.direction)} ${label}`;
  }

  function syncText(shareId: string): string {
    const progress = read(progressByShare)[shareId] ?? null;
    if (!progress) return t("sync.ready");
    if (progress.isError) return t("sync.needsAttention");
    if (progress.phase === "completed") return t("sync.upToDate");
    return t("sync.syncing");
  }

  function deviceCountText(shareId: string): string {
    const count = (read(peersByShare)[shareId] ?? []).length;
    return count === 0
      ? t("network.noDevices")
      : tf("swarm.devices", { count });
  }

  function activityText(shareId: string): string {
    const latest = read(activity).reduce<ActivityEvent | null>(
      (newest, event) => {
        if (event.shareId !== shareId) return newest;
        if (!newest) return event;
        return Date.parse(event.createdAt) > Date.parse(newest.createdAt)
          ? event
          : newest;
      },
      null,
    );
    return latest
      ? new Date(latest.createdAt).toLocaleString()
      : t("network.noActivity");
  }

  function toggle(shareId: string) {
    expanded.value = {
      ...expanded.value,
      [shareId]: !expanded.value[shareId],
    };
  }

  <section class="panel p-4 md:p-5 space-y-3" data-testid="NetworkView">
    <div>
      <h2 class="text-lg font-semibold text-(--color-text-heading)">
        {t("network.title")}
      </h2>
      <p class="text-xs text-(--color-text-muted) mt-1">{t("network.intro")}</p>
    </div>

    @if (read(shares).length === 0) {
      <p class="text-sm text-(--color-text-muted)">{t("network.empty")}</p>
    } @else {
      <>
        <table
          class="hidden md:table w-full text-sm"
          data-testid="NetworkTable"
        >
          <caption class="sr-only">{t("network.title")}</caption>
          <thead>
            <tr class="text-left text-xs uppercase tracking-[0.1em] text-(--color-text-label)">
              <th scope="col" class="py-2 pr-3">
                {t("network.folder")}
              </th>
              <th scope="col" class="py-2 pr-3">
                {t("network.role")}
              </th>
              <th scope="col" class="py-2 pr-3">
                {t("network.devices")}
              </th>
              <th scope="col" class="py-2 pr-3">
                {t("network.direction")}
              </th>
              <th scope="col" class="py-2 pr-3">
                {t("network.sync")}
              </th>
              <th scope="col" class="py-2 pr-3">
                {t("network.lastActivity")}
              </th>
              <th scope="col" class="py-2">
                <span class="sr-only">{t("network.expand")}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            @for (const share of read(shares); key share.id) {
              <>
                <tr class="border-t border-(--color-border)">
                  <th
                    scope="row"
                    class="py-2 pr-3 text-left font-medium text-(--color-text-heading)"
                  >
                    <span
                      class="block truncate max-w-[16rem]"
                      title={share.name || t("card.unnamed")}
                    >
                      {share.name || t("card.unnamed")}
                    </span>
                  </th>
                  <td class="py-2 pr-3 text-(--color-text-secondary)">
                    {roleLabel(share.id)}
                  </td>
                  <td class="py-2 pr-3 text-(--color-text-secondary) tabular-nums">
                    {deviceCountText(share.id)}
                  </td>
                  <td class="py-2 pr-3 text-(--color-text-secondary)">
                    {directionText(share.id)}
                  </td>
                  <td class="py-2 pr-3 text-(--color-text-secondary)">
                    {syncText(share.id)}
                  </td>
                  <td class="py-2 pr-3 text-(--color-text-muted) text-xs">
                    {activityText(share.id)}
                  </td>
                  <td class="py-2 text-right">
                    <button
                      type="button"
                      class="btn btn-ghost text-xs"
                      aria-expanded={Boolean(expanded.value[share.id])}
                      aria-controls={`network-details-${share.id}`}
                      onClick={() => toggle(share.id)}
                    >
                      {expanded.value[share.id]
                        ? t("network.collapse")
                        : t("network.expand")}
                    </button>
                  </td>
                </tr>
                @if (expanded.value[share.id]) {
                  <tr
                    id={`network-details-${share.id}`}
                    class="border-t border-(--color-border)"
                  >
                    <td colspan={7} class="py-3">
                      <div class="space-y-3">
                        <ShareSyncStatus
                          progress={track(
                            () => read(progressByShare)[share.id] ?? null,
                          )}
                        />
                        <SharePeerList
                          peers={track(
                            () => read(peersByShare)[share.id] ?? [],
                          )}
                        />
                        <button
                          type="button"
                          class="action-secondary"
                          onClick={() => onOpenFolder(share.id)}
                        >
                          {t("folder.details")}
                        </button>
                      </div>
                    </td>
                  </tr>
                }
              </>
            }
          </tbody>
        </table>

        <ul class="md:hidden space-y-2" data-testid="NetworkList">
          @for (const share of read(shares); key share.id) {
            <li class="action-row flex-col items-stretch gap-2">
              <div class="min-w-0">
                <p class="text-sm font-semibold text-(--color-text-heading) truncate">
                  {share.name || t("card.unnamed")}
                </p>
                <p class="text-xs text-(--color-text-secondary) mt-1">
                  {`${roleLabel(share.id)} · ${deviceCountText(share.id)}`}
                </p>
                <p class="text-xs text-(--color-text-muted) mt-1">
                  {`${directionText(share.id)} · ${syncText(share.id)}`}
                </p>
                <p class="text-xs text-(--color-text-muted) mt-1">
                  {activityText(share.id)}
                </p>
              </div>
              <button
                type="button"
                class="action-secondary"
                aria-expanded={Boolean(expanded.value[share.id])}
                aria-controls={`network-details-mobile-${share.id}`}
                onClick={() => toggle(share.id)}
              >
                {expanded.value[share.id]
                  ? t("network.collapse")
                  : t("network.expand")}
              </button>
              @if (expanded.value[share.id]) {
                <div
                  id={`network-details-mobile-${share.id}`}
                  class="space-y-3"
                >
                  <ShareSyncStatus
                    progress={track(
                      () => read(progressByShare)[share.id] ?? null,
                    )}
                  />
                  <SharePeerList
                    peers={track(() => read(peersByShare)[share.id] ?? [])}
                  />
                  <button
                    type="button"
                    class="action-secondary"
                    onClick={() => onOpenFolder(share.id)}
                  >
                    {t("folder.details")}
                  </button>
                </div>
              }
            </li>
          }
        </ul>
      </>
    }
  </section>
}
