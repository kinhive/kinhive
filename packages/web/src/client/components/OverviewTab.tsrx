import type {
  Share,
  NodeInfo,
  IssuedTicket,
  JoinedTicket,
} from "../api-contracts.mts";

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
  <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
    <div class="metric-card">
      <div class="metric-label">"Shares"</div>
      <div class="metric-value">{shares.length}</div>
    </div>
    <div class="metric-card">
      <div class="metric-label">"Issued Tickets (pending)"</div>
      <div class="metric-value">
        {issuedTickets.filter((t) => t.status === "pending").length}
      </div>
    </div>
    <div class="metric-card">
      <div class="metric-label">"Joined Tickets"</div>
      <div class="metric-value">{joinedTickets.length}</div>
    </div>
  </div>

  <div class="panel p-5 space-y-3">
    <h2
      class="text-lg font-semibold text-[var(--color-text-heading)]"
    >"Node Health"</h2>
    if (nodeInfo) {
      <div
        class="grid grid-cols-1 md:grid-cols-2 gap-3 text-sm text-[var(--color-text-secondary)]"
      >
        <div>
          <div class="field-label">"Node Id"</div>
          <div class="font-mono text-xs break-all">{nodeInfo.nodeId}</div>
        </div>
        <div>
          <div class="field-label">"Relay"</div>
          <div>{nodeInfo.nodeAddr.relayUrl || "Direct only"}</div>
        </div>
        <div>
          <div class="field-label">"Known Addresses"</div>
          <div>{nodeInfo.nodeAddr.addresses?.length || 0}</div>
        </div>
        <div>
          <div class="field-label">"Active Watchers"</div>
          <div>{nodeInfo.activeWatchers}</div>
        </div>
      </div>
    } else if (nodeInfoError) {
      <p class="text-sm text-rose-700">{nodeInfoError}</p>
    } else {
      <p
        class="text-sm text-[var(--color-text-muted)]"
      >"Fetching node status..."</p>
    }
  </div>
}
