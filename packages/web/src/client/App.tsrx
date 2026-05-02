import { track } from "ripple";
import { useShares } from "./hooks/useShares.tsrx";
import { useNodeInfo } from "./hooks/useNodeInfo.tsrx";
import { useMounts } from "./hooks/useMounts.tsrx";
import { useTickets } from "./hooks/useTickets.tsrx";
import { usePeers } from "./hooks/usePeers.tsrx";
import { useActivity } from "./hooks/useActivity.tsrx";
import { ErrorDisplay } from "./components/ErrorDisplay.tsrx";
import { ShareList } from "./components/ShareList.tsrx";
import { ShareDetails } from "./components/ShareDetails.tsrx";
import { CreateShareForm } from "./components/CreateShareForm.tsrx";
import { JoinShareForm } from "./components/JoinShareForm.tsrx";
import { IssueTicketForm } from "./components/IssueTicketForm.tsrx";
import { OverviewTab } from "./components/OverviewTab.tsrx";
import { TicketsTab } from "./components/TicketsTab.tsrx";
import { PeersTab } from "./components/PeersTab.tsrx";
import { MountsTab } from "./components/MountsTab.tsrx";
import { CommandPalette } from "./components/CommandPalette.tsrx";
import { ActivityStream } from "./components/ActivityStream.tsrx";
import { ThemeToggle } from "./components/ThemeToggle.tsrx";
import { apiDataClient } from "./api-data.mts";
import type { TicketConstraint } from "./api-contracts.mts";
import { apiQueryClient } from "./cache/queryClient.mts";
import { queryKeys } from "./cache/queryKeys.mts";
import { pathPicker } from "./utils/pathPicker.mts";
import "./tailwind.css";

type WorkspaceTab = "overview" | "shares" | "tickets" | "peers" | "mounts";

export component App() {
  const &{ lastError, shares, createShare, joinShare, refreshShares } =
    useShares();
  const &{ nodeInfo, nodeInfoError } = useNodeInfo();
  const &{ mounts, mountsLoading, mountsError } = useMounts();
  const &{
    issuedTickets,
    joinedTickets,
    ticketsError,
    refreshTickets,
    revokeIssuedTicket,
  } = useTickets();
  const &{ peers, peersLoading, peersError, revokePeer } = usePeers();
  const &{ activity, activityError } = useActivity();

  let &[activeTab] = track<WorkspaceTab>("overview");
  let &[selectedShareId] = track<string | null>(null);
  let &[createModalOpen] = track(false);
  let &[joinModalOpen] = track(false);

  async function pickPath(): Promise<string | undefined> {
    const selected = await pathPicker.pickPath();
    return selected ?? undefined;
  }

  async function onCreate(name: string, rootPath?: string) {
    await createShare(name, rootPath);
    await apiQueryClient.invalidateQueries(
      { queryKey: [...queryKeys.mounts()] },
    );
    createModalOpen = false;
    activeTab = "shares";
  }

  async function onJoin(ticket: string, rootPath?: string) {
    await joinShare(ticket, rootPath);
    await apiQueryClient.invalidateQueries(
      { queryKey: [...queryKeys.mounts()] },
    );
    await refreshTickets();
    activeTab = "tickets";
  }

  async function onIssueTicket(
    shareId: string,
    mode: "Read" | "Write",
    expiresAt?: string,
    constraints?: TicketConstraint[],
  ) {
    await apiDataClient.issueShareTicket(
      { docId: shareId, mode, expiresAt, constraints },
    );
    await refreshTickets();
    activeTab = "tickets";
  }

  <div class="min-h-screen">
    <header class="app-header px-5 py-4 md:px-8 md:py-5">
      <div
        class="max-w-[1400px] mx-auto flex items-center justify-between gap-4"
      >
        <div>
          <p
            class="text-xs uppercase tracking-[0.2em] text-[var(--color-text-label)]"
          >"Kinhive Local Node"</p>
          <h1
            class="text-2xl font-semibold text-[var(--color-text-heading)]"
          >"Filesharing Control Plane"</h1>
        </div>
        <div class="flex items-center gap-2">
          <ThemeToggle />
          <button
            class="action-secondary"
            onClick={() => {
              createModalOpen = true;
            }}
          >"New Share"</button>
          <button
            class="action-primary"
            onClick={() => {
              joinModalOpen = true;
            }}
          >"Join Ticket"</button>
        </div>
      </div>
    </header>

    <main
      class="max-w-[1400px] mx-auto p-4 md:p-8 grid grid-cols-1 xl:grid-cols-[220px_1fr_320px] gap-4 md:gap-6 xl:min-h-[calc(100vh-140px)] xl:items-start"
    >
      <aside class="panel p-3 xl:h-[calc(100vh-172px)] xl:overflow-y-auto">
        <p
          class="px-3 py-2 text-xs uppercase tracking-[0.2em] text-[var(--color-text-label)]"
        >"Workspace"</p>
        <div class="space-y-1">
          <button
            class={`nav-item ${
              activeTab === "overview" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "overview";
            }}
          >"Overview"</button>
          <button
            class={`nav-item ${
              activeTab === "shares" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "shares";
            }}
          >"Shares"</button>
          <button
            class={`nav-item ${
              activeTab === "tickets" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "tickets";
            }}
          >"Tickets"</button>
          <button
            class={`nav-item ${activeTab === "peers" ? "nav-item-active" : ""}`}
            onClick={() => {
              activeTab = "peers";
            }}
          >"Peers"</button>
          <button
            class={`nav-item ${
              activeTab === "mounts" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "mounts";
            }}
          >"Mounts"</button>
        </div>
      </aside>

      <section class="space-y-4">
        if (lastError) {
          <ErrorDisplay error={lastError} />
        }

        if (activeTab === "overview") {
          <OverviewTab
            {shares}
            {nodeInfo}
            {nodeInfoError}
            {issuedTickets}
            {joinedTickets}
          />
        }

        if (activeTab === "shares") {
          <div class="space-y-4">
            <IssueTicketForm {shares} {mounts} {onIssueTicket} />
          </div>

          <ShareList
            {shares}
            {lastError}
            onSelectShare={(shareId) => {
              selectedShareId = shareId;
            }}
          />
        }

        if (activeTab === "tickets") {
          <TicketsTab
            {issuedTickets}
            {joinedTickets}
            {ticketsError}
            onRevokeTicket={revokeIssuedTicket}
          />
        }

        if (activeTab === "peers") {
          <PeersTab
            {peers}
            {peersLoading}
            {peersError}
            onRevokePeer={revokePeer}
          />
        }

        if (activeTab === "mounts") {
          <MountsTab {mounts} {mountsLoading} {mountsError} />
        }
      </section>

      <ActivityStream {activity} {activityError} />
    </main>

    <CreateShareForm
      isOpen={createModalOpen}
      {mounts}
      onClose={() => {
        createModalOpen = false;
      }}
      onCreateShare={onCreate}
      onPickPath={pickPath}
    />

    <CommandPalette
      onNavigate={(tab) => {
        activeTab = tab;
      }}
      onOpenCreate={() => {
        createModalOpen = true;
      }}
      onOpenJoin={() => {
        joinModalOpen = true;
      }}
    />

    <JoinShareForm
      isOpen={joinModalOpen}
      {mounts}
      onClose={() => {
        joinModalOpen = false;
      }}
      onJoinShare={onJoin}
      onPickPath={pickPath}
    />

    if (selectedShareId) {
      <ShareDetails
        shareId={selectedShareId}
        onClose={() => {
          selectedShareId = null;
        }}
        onShareRemoved={() => {
          selectedShareId = null;
          refreshShares();
        }}
      />
    }
  </div>
}
