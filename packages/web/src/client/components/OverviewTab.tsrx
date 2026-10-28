import type {
  Share,
  NodeInfo,
  IssuedTicket,
  JoinedTicket,
} from "../api-contracts.mts";
import { t } from "../i18n/index.mts";

export component OverviewTab(&{
  shares,
  nodeInfo,
  nodeInfoError,
  issuedTickets,
  joinedTickets,
}: {
  shares: Share[];
  nodeInfo: NodeInfo | null;
  nodeInfoError: string | null;
  issuedTickets: IssuedTicket[];
  joinedTickets: JoinedTicket[];
}) {
  <div class="grid grid-cols-3 gap-3">
    <div class="metric-card">
      <div class="metric-label">{t("nav.folders")}</div>
      <div class="metric-value">{shares.length}</div>
    </div>
    <div class="metric-card">
      <div class="metric-label">{t("nav.links")}</div>
      <div class="metric-value">
        {issuedTickets.filter((ticket) => ticket.status === "pending").length}
      </div>
    </div>
    <div class="metric-card">
      <div class="metric-label">{t("nav.shared")}</div>
      <div class="metric-value">{joinedTickets.length}</div>
    </div>
  </div>

  <div class="panel p-5 space-y-3">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      {t("device.this")}
    </h2>
    if (nodeInfo) {
      <div
        class="grid grid-cols-1 md:grid-cols-2 gap-3 text-sm text-(--color-text-secondary)"
      >
        <div>
          <h3 class="field-label">{t("device.id")}</h3>
          <div class="font-mono text-xs break-all">{nodeInfo.nodeId}</div>
        </div>
        <div>
          <h3 class="field-label">{t("device.tech")}</h3>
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
      <p class="text-sm text-rose-700">{nodeInfoError}</p>
    } else {
      <p class="text-sm text-(--color-text-muted)">
        {t("overview.fetching")}
      </p>
    }
  </div>
}
