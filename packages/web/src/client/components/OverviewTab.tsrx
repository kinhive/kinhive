import type {
  IssuedTicket,
  NodeInfo,
  Share,
  SharePeer,
} from "../api-contracts.mts";
import type { AttentionQueue as Queue } from "../home/attentionQueue.mts";
import { t, tf } from "../i18n/index.mts";
import { track } from "ripple";
import { read, type Reactive } from "../utils/reactive.mts";
import { AttentionQueue } from "./AttentionQueue.tsrx";
import { SwarmChip } from "./SwarmChip.tsrx";

/**
 * The home page: status line, what needs attention, the user's folders, then
 * this device.
 *
 * The skeleton is the one Story 84 shipped; the queue and the per-row chip are
 * the phase-1 additions. Every number comes from `useHomeSummary`, so this
 * component only decides what to draw.
 *
 * Each value below is produced by a module-level function rather than an inline
 * `const`: the compiler wraps a call in a derived, so the value re-reads its
 * props when they change. A bare `const x = props.y ? … : …` is evaluated once
 * at setup and never again.
 */

function statusLabel(nodeInfo: NodeInfo | null, error: string | null): string {
  if (nodeInfo) return t("overview.online");
  return error ? t("overview.offline") : t("overview.checking");
}

function pendingCount(issuedTickets: IssuedTicket[]): number {
  return issuedTickets.filter((ticket) => ticket.status === "pending").length;
}

/**
 * A node that has never answered is not "fresh", it is "unknown": the
 * fresh-node state belongs to a reachable node that owns nothing yet.
 */
function isFreshNode(nodeInfo: NodeInfo | null, shares: Share[]): boolean {
  return nodeInfo !== null && shares.length === 0;
}

function hasAnyDevice(peersByShare: Record<string, SharePeer[]>): boolean {
  return Object.values(peersByShare).some((peers) => peers.length > 0);
}

function staleSince(lastSyncedAt: number | null): string | null {
  return lastSyncedAt === null
    ? null
    : new Date(lastSyncedAt).toLocaleTimeString();
}

function statusLine(
  nodeInfo: NodeInfo | null,
  error: string | null,
  shares: Share[],
  issuedTickets: IssuedTicket[],
): string {
  return `${statusLabel(nodeInfo, error)} · ${t(
    "overview.folders",
  )}: ${shares.length} · ${t("overview.pending")}: ${pendingCount(
    issuedTickets,
  )}`;
}

function degradedText(lastSyncedAt: number | null): string {
  return tf("degraded.banner", {
    time: staleSince(lastSyncedAt) ?? t("overview.checking"),
  });
}

export function OverviewTab({
  shares,
  nodeInfo,
  nodeInfoError,
  issuedTickets,
  queue,
  peersByShare,
  lastSyncedAt,
  onShowAllFolders,
  onOpenFolder,
  onShowInvites,
  onShowNetwork,
  onShareFolder,
  onAddFromLink,
}: {
  shares: Reactive<Share[]>;
  nodeInfo: Reactive<NodeInfo | null>;
  nodeInfoError: Reactive<string | null>;
  issuedTickets: Reactive<IssuedTicket[]>;
  queue: Reactive<Queue>;
  peersByShare: Reactive<Record<string, SharePeer[]>>;
  lastSyncedAt: Reactive<number | null>;
  onShowAllFolders: () => void;
  onOpenFolder: (shareId: string) => void;
  onShowInvites: () => void;
  onShowNetwork: () => void;
  onShareFolder: () => void;
  onAddFromLink: () => void;
}) @{
  function info(): NodeInfo | null {
    return read(nodeInfo);
  }

  <>
    <div class="flex items-center justify-between gap-3 flex-wrap">
      <p class="text-sm font-semibold text-(--color-text-heading)">
        {statusLine(
          read(nodeInfo),
          read(nodeInfoError),
          read(shares),
          read(issuedTickets),
        )}
      </p>
      <button type="button" class="action-secondary" onClick={onShowNetwork}>
        {t("overview.network")}
      </button>
    </div>

    @if (read(nodeInfoError)) {
      <div
        class="bg-(--color-warning-bg) border border-(--color-warning-border) rounded-xl p-3 text-sm text-(--color-warning)"
        role="status"
        data-testid="DegradedBanner"
      >
        {degradedText(read(lastSyncedAt))}
      </div>
    }

    <AttentionQueue
      queue={queue}
      onOpenFolder={onOpenFolder}
      onShowInvites={onShowInvites}
    />

    @if (isFreshNode(read(nodeInfo), read(shares))) {
      <div class="panel p-4 md:p-5 space-y-3" data-testid="FreshNode">
        <h2 class="text-lg font-semibold text-(--color-text-heading)">
          {t("overview.freshTitle")}
        </h2>
        <p class="text-sm text-(--color-text-secondary)">
          {t("overview.freshBody")}
        </p>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
          <button type="button" class="action-primary" onClick={onShareFolder}>
            {t("action.shareFolder")}
          </button>
          <button
            type="button"
            class="action-secondary"
            onClick={onAddFromLink}
          >
            {t("action.addFromLink")}
          </button>
        </div>
      </div>
    } @else {
      <div class="panel p-4 md:p-5 space-y-2">
        <div class="flex items-center justify-between gap-3">
          <h2 class="text-lg font-semibold text-(--color-text-heading)">
            {t("nav.folders")}
          </h2>
          <button
            type="button"
            class="action-secondary"
            onClick={onShowAllFolders}
          >
            {t("overview.allFolders")}
          </button>
        </div>
        @if (read(shares).length === 0) {
          <p class="text-sm text-(--color-text-muted)">
            {t("list.emptyTitle")}
          </p>
        } @else {
          <>
            @if (!hasAnyDevice(read(peersByShare))) {
              <p
                class="text-xs text-(--color-text-muted)"
                data-testid="NoDevicesBanner"
              >
                {t("overview.noDevices")}
              </p>
            }
            <ul class="space-y-1" data-testid="HomeFolderList">
              @for (const share of read(shares).slice(0, 3); key share.id) {
                <li class="flex items-center gap-2 min-w-0">
                  <button
                    type="button"
                    class="min-w-0 flex-1 text-left min-h-11 flex items-center"
                    onClick={() => onOpenFolder(share.id)}
                  >
                    <span
                      class="truncate text-sm font-medium text-(--color-text-heading)"
                      title={share.name || t("card.unnamed")}
                    >
                      {share.name || t("card.unnamed")}
                    </span>
                  </button>
                  <SwarmChip
                    folderName={track(() => share.name || t("card.unnamed"))}
                    peers={track(() => read(peersByShare)[share.id] ?? [])}
                  />
                  <span
                    class={`shrink-0 px-2 py-0.5 rounded text-[10px] font-bold border ${
                      share.capability === "Write"
                        ? "bg-(--color-success-bg) text-(--color-success) border-(--color-success-border)"
                        : "bg-(--color-secondary-bg) text-(--color-text-nav) border-(--color-border-strong)"
                    }`}
                  >
                    {share.capability === "Write"
                      ? t("access.edit")
                      : t("access.view")}
                  </span>
                </li>
              }
            </ul>
          </>
        }
      </div>
    }

    <div class="panel p-4 md:p-5 space-y-2">
      <h2 class="text-lg font-semibold text-(--color-text-heading)">
        {t("device.this")}
      </h2>
      <details>
        <summary class="min-h-11 flex items-center text-sm font-semibold text-(--color-text-secondary) cursor-pointer">
          {t("device.tech")}
        </summary>
        @if (info()) {
          <div class="grid grid-cols-1 md:grid-cols-2 gap-3 pt-2 text-sm text-(--color-text-secondary)">
            <div>
              <h3 class="field-label">{t("device.id")}</h3>
              <div class="font-mono text-xs break-all">{info()!.nodeId}</div>
            </div>
            <div class="space-y-1">
              <div>
                {`${t("overview.relay")}: ${
                  info()!.nodeAddr.relayUrl || t("overview.directOnly")
                }`}
              </div>
              <div>
                {`${t("overview.addresses")}: ${
                  info()!.nodeAddr.addresses?.length || 0
                }`}
              </div>
              <div>{`${t("overview.watchers")}: ${info()!.activeWatchers}`}</div>
            </div>
          </div>
        } @else if (read(nodeInfoError)) {
          <p class="pt-2 text-sm text-rose-700">{read(nodeInfoError)}</p>
        } @else {
          <p class="pt-2 text-sm text-(--color-text-muted)">
            {t("overview.fetching")}
          </p>
        }
      </details>
    </div>
  </>
}
