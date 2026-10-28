import type { Share, NodeInfo, IssuedTicket } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";

export component OverviewTab(&{
  shares,
  nodeInfo,
  nodeInfoError,
  issuedTickets,
  onShowAllFolders,
}: {
  shares: Share[];
  nodeInfo: NodeInfo | null;
  nodeInfoError: string | null;
  issuedTickets: IssuedTicket[];
  onShowAllFolders: () => void;
}) {
  const pendingCount = issuedTickets.filter(
    (ticket) => ticket.status === "pending",
  ).length;
  const statusLabel =
    nodeInfo
      ? t("overview.online")
      : nodeInfoError
        ? t("overview.offline")
        : t("overview.checking");

  <p class="text-sm font-semibold text-(--color-text-heading)">
    {`${statusLabel} · ${t("overview.folders")}: ${shares.length} · ${t(
      "overview.pending",
    )}: ${pendingCount}`}
  </p>

  <div class="panel p-4 md:p-5 space-y-2">
    <div class="flex items-center justify-between gap-3">
      <h2 class="text-lg font-semibold text-(--color-text-heading)">
        {t("nav.folders")}
      </h2>
      <button type="button" class="action-secondary" onClick={onShowAllFolders}>
        {t("overview.allFolders")}
      </button>
    </div>
    if (shares.length === 0) {
      <p class="text-sm text-(--color-text-muted)">{t("list.emptyTitle")}</p>
    } else {
      <ul class="space-y-1">
        for (const share of shares.slice(0, 3); key share.id) {
          <li class="flex items-center gap-2 min-w-0">
            <span
              class="truncate text-sm font-medium text-(--color-text-heading)"
              title={share.name || t("card.unnamed")}
            >
              {share.name || t("card.unnamed")}
            </span>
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
    }
  </div>

  <div class="panel p-4 md:p-5 space-y-2">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      {t("device.this")}
    </h2>
    <details>
      <summary
        class="min-h-11 flex items-center text-sm font-semibold text-(--color-text-secondary) cursor-pointer"
      >
        {t("device.tech")}
      </summary>
      if (nodeInfo) {
        <div
          class="grid grid-cols-1 md:grid-cols-2 gap-3 pt-2 text-sm text-(--color-text-secondary)"
        >
          <div>
            <h3 class="field-label">{t("device.id")}</h3>
            <div class="font-mono text-xs break-all">{nodeInfo.nodeId}</div>
          </div>
          <div class="space-y-1">
            <div>
              {`${t("overview.relay")}: ${
                nodeInfo.nodeAddr.relayUrl || t("overview.directOnly")
              }`}
            </div>
            <div>
              {`${t("overview.addresses")}: ${
                nodeInfo.nodeAddr.addresses?.length || 0
              }`}
            </div>
            <div>{`${t("overview.watchers")}: ${nodeInfo.activeWatchers}`}</div>
          </div>
        </div>
      } else if (nodeInfoError) {
        <p class="pt-2 text-sm text-rose-700">{nodeInfoError}</p>
      } else {
        <p class="pt-2 text-sm text-(--color-text-muted)">
          {t("overview.fetching")}
        </p>
      }
    </details>
  </div>
}
