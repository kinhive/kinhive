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
import { OverviewTab } from "./components/OverviewTab.tsrx";
import { TicketsTab } from "./components/TicketsTab.tsrx";
import { SharedWithMeTab } from "./components/SharedWithMeTab.tsrx";
import { PeersTab } from "./components/PeersTab.tsrx";
import { MountsTab } from "./components/MountsTab.tsrx";
import { CommandPalette } from "./components/CommandPalette.tsrx";
import { ActivityStream } from "./components/ActivityStream.tsrx";
import { ThemeToggle } from "./components/ThemeToggle.tsrx";
import { apiQueryClient } from "./cache/queryClient.mts";
import { queryKeys } from "./cache/queryKeys.mts";
import { pathPicker } from "./utils/pathPicker.mts";
import "./tailwind.css";
import type { WorkspaceTab } from "./types.mts";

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

  let &[activeTab] = track<WorkspaceTab>("status");
  let &[selectedShareId] = track<string | null>(null);
  let &[createModalOpen] = track(false);
  let &[joinModalOpen] = track(false);

  async function pickPath(): Promise<string | undefined> {
    const selected = await pathPicker.pickPath();
    return selected ?? undefined;
  }

  async function onCreate(name: string, rootPath?: string) {
    await createShare(name, rootPath);
    await apiQueryClient.invalidateQueries({
      queryKey: [...queryKeys.mounts()],
    });
    createModalOpen = false;
    activeTab = "folders";
  }

  async function onJoin(ticket: string, rootPath?: string) {
    await joinShare(ticket, rootPath);
    await apiQueryClient.invalidateQueries({
      queryKey: [...queryKeys.mounts()],
    });
    await refreshTickets();
    activeTab = "shared";
  }

  <div class="min-h-screen">
    <header class="app-header px-5 py-4 md:px-8 md:py-5">
      <div class="max-w-350 mx-auto flex items-center justify-between gap-4">
        <div>
          <p
            class="text-xs uppercase tracking-[0.2em] text-(--color-text-label)"
          >
            "Kinhive"
          </p>
          <h1 class="text-2xl font-semibold text-(--color-text-heading)">
            "Filesharing Control Plane"
          </h1>
        </div>
        <div class="flex items-center gap-2">
          <ThemeToggle />
          <button
            class="action-secondary"
            onClick={() => {
              createModalOpen = true;
            }}
          >
            "Share a Folder"
          </button>
          <button
            class="action-primary"
            onClick={() => {
              joinModalOpen = true;
            }}
          >
            "Join Shared Folder"
          </button>
        </div>
      </div>
    </header>

    <main
      class="max-w-350 mx-auto p-4 md:p-8 grid grid-cols-1 xl:grid-cols-[220px_1fr_320px] gap-4 md:gap-6 xl:min-h-[calc(100vh-140px)] xl:items-start"
    >
      <aside class="panel p-3 xl:h-[calc(100vh-172px)] xl:overflow-y-auto">
        <p
          class="px-3 py-2 text-xs uppercase tracking-[0.2em] text-(--color-text-label)"
        >
          "Workspace"
        </p>
        <div class="space-y-1">
          <button
            class={`nav-item ${
              activeTab === "status" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "status";
            }}
          >
            "Status"
          </button>
          <button
            class={`nav-item ${
              activeTab === "folders" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "folders";
            }}
          >
            "Folders"
          </button>
          <button
            class={`nav-item ${activeTab === "links" ? "nav-item-active" : ""}`}
            onClick={() => {
              activeTab = "links";
            }}
          >
            "Links"
          </button>
          <button
            class={`nav-item ${
              activeTab === "shared" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "shared";
            }}
          >
            "Shared with me"
          </button>
          <button
            class={`nav-item ${
              activeTab === "people" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "people";
            }}
          >
            "People"
          </button>
          <button
            class={`nav-item ${
              activeTab === "storage" ? "nav-item-active" : ""
            }`}
            onClick={() => {
              activeTab = "storage";
            }}
          >
            "Storage"
          </button>
        </div>
      </aside>

      <section class="space-y-4">
        if (lastError) {
          <ErrorDisplay error={lastError} />
        }

        if (activeTab === "status") {
          <OverviewTab
            {shares}
            {nodeInfo}
            {nodeInfoError}
            {issuedTickets}
            {joinedTickets}
          />
        }

        if (activeTab === "folders") {
          <ShareList
            {shares}
            {lastError}
            onSelectShare={(shareId) => {
              selectedShareId = shareId;
            }}
          />
        }

        if (activeTab === "links") {
          <TicketsTab
            {issuedTickets}
            {ticketsError}
            {shares}
            onRevokeTicket={revokeIssuedTicket}
          />
        }

        if (activeTab === "shared") {
          <SharedWithMeTab {joinedTickets} {ticketsError} />
        }

        if (activeTab === "people") {
          <PeersTab
            {peers}
            {peersLoading}
            {peersError}
            onRevokePeer={revokePeer}
          />
        }

        if (activeTab === "storage") {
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
        {mounts}
        onClose={() => {
          selectedShareId = null;
        }}
        onTicketIssued={refreshTickets}
        onShareRemoved={() => {
          selectedShareId = null;
          refreshShares();
        }}
      />
    }
  </div>
}
