import { effect, track } from "ripple";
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
import { SettingsTab } from "./components/SettingsTab.tsrx";
import { AppNav } from "./components/AppNav.tsrx";
import { CommandPalette } from "./components/CommandPalette.tsrx";
import { ActivityStream } from "./components/ActivityStream.tsrx";
import { ThemeToggle } from "./components/ThemeToggle.tsrx";
import { apiQueryClient } from "./cache/queryClient.mts";
import { queryKeys } from "./cache/queryKeys.mts";
import { pathPicker } from "./utils/pathPicker.mts";
import { NAV_ITEMS } from "./navigation.mts";
import { t } from "./i18n/index.mts";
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
  let &[isNavOpen] = track(false);
  let &[menuButtonEl] = track<HTMLButtonElement | null>(null);
  let &[mainEl] = track<HTMLElement | null>(null);

  function toggleNav() {
    isNavOpen = !isNavOpen;
  }

  function closeNav() {
    isNavOpen = false;
    menuButtonEl?.focus();
  }

  effect(() => {
    mainEl?.toggleAttribute("inert", isNavOpen);
  });

  effect(() => {
    const query = window.matchMedia("(min-width: 1024px)");
    const resetDrawer = () => {
      isNavOpen = false;
    };
    query.addEventListener("change", resetDrawer);
    return () => {
      query.removeEventListener("change", resetDrawer);
    };
  });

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
        <div class="flex items-center gap-3 min-w-0">
          <button
            type="button"
            class="btn btn-ghost btn-icon lg:hidden"
            aria-label={t("app.menu")}
            aria-expanded={isNavOpen ? "true" : "false"}
            aria-controls="app-nav"
            ref={(el: HTMLButtonElement | null) => {
              menuButtonEl = el;
            }}
            onClick={toggleNav}
          >
            "☰"
          </button>
          <div class="min-w-0">
            <h1 class="text-2xl font-semibold text-(--color-text-heading)">
              {t("app.title")}
            </h1>
          </div>
        </div>
        <div class="flex items-center gap-2">
          <ThemeToggle />
          <button
            class="action-secondary"
            onClick={() => {
              createModalOpen = true;
            }}
          >
            {t("action.shareFolder")}
          </button>
          <button
            class="action-primary"
            onClick={() => {
              joinModalOpen = true;
            }}
          >
            {t("action.addFromLink")}
          </button>
        </div>
      </div>
    </header>

    <div
      class="max-w-350 mx-auto p-4 md:p-8 flex flex-col lg:flex-row lg:items-start gap-4 md:gap-6 xl:min-h-[calc(100vh-140px)]"
    >
      <AppNav
        items={NAV_ITEMS}
        active={activeTab}
        isOpen={isNavOpen}
        onSelect={(tab) => {
          activeTab = tab;
        }}
        onClose={closeNav}
      />

      <main
        ref={(el: HTMLElement | null) => {
          mainEl = el;
        }}
        class="flex-1 min-w-0 flex items-start gap-4 md:gap-6"
      >
        <section class="flex-1 min-w-0 max-w-[960px] space-y-3">
          if (lastError) {
            <ErrorDisplay error={lastError} />
          }

          if (activeTab === "status") {
            <OverviewTab
              {shares}
              {nodeInfo}
              {nodeInfoError}
              {issuedTickets}
              onShowAllFolders={() => {
                activeTab = "folders";
              }}
            />
            <div data-testid="ActivityCard" class="xl:hidden">
              <ActivityStream {activity} {activityError} />
            </div>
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
            <SettingsTab {mounts} {mountsLoading} {mountsError} />
          }
        </section>

        <div
          data-testid="ActivityRail"
          class="hidden xl:block w-[320px] shrink-0"
        >
          <ActivityStream {activity} {activityError} />
        </div>
      </main>
    </div>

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
