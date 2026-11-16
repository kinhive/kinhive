import { effect, track } from "ripple";
import { useShares } from "./hooks/useShares.tsrx";
import { useMounts } from "./hooks/useMounts.tsrx";
import { useTickets } from "./hooks/useTickets.tsrx";
import { usePeers } from "./hooks/usePeers.tsrx";
import { useHomeSummary } from "./home/homeSummaryStore.tsrx";
import { AppHeader } from "./components/AppHeader.tsrx";
import { PrimaryActionFab } from "./components/PrimaryActionFab.tsrx";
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
import { NetworkView } from "./components/NetworkView.tsrx";
import { AppNav } from "./components/AppNav.tsrx";
import { CommandPalette } from "./components/CommandPalette.tsrx";
import { ActivityStream } from "./components/ActivityStream.tsrx";
import { ThemeToggle } from "./components/ThemeToggle.tsrx";
import { apiQueryClient } from "./cache/queryClient.mts";
import { queryKeys } from "./cache/queryKeys.mts";
import { pathPicker } from "./utils/pathPicker.mts";
import { NAV_ITEMS } from "./navigation.mts";
import { t } from "./i18n/index.mts";
import { shortPeerId } from "./utils/formatters.mts";
import "./tailwind.css";
import type { WorkspaceTab } from "./types.mts";

/**
 * The one error the page-level banner shows. A failed read and a failed
 * mutation are both worth surfacing, and the read is the one that leaves the
 * page looking empty rather than broken, so it wins when both are set.
 */
function pageError(
  sharesError: string | null,
  actionError: string | null,
): string {
  return sharesError ?? actionError ?? "";
}

export component App() {
  // `useHomeSummary` owns every home-page poll (folder list, node, peers,
  // activity, invites and the per-folder sweep), so the per-domain hooks run
  // with `poll: false` and keep only their mutations.
  const &{
    shares,
    orderedShares,
    sharesError,
    nodeInfo,
    nodeInfoError,
    activity,
    activityError,
    peers,
    peersLoading,
    peersError,
    issuedTickets,
    joinedTickets,
    ticketsError,
    peersByShare,
    progressByShare,
    queue,
    lastSyncedAt,
    refresh: refreshSummary,
    refreshPeers: refreshSummaryPeers,
    setActive: setSummaryActive,
  } = useHomeSummary();
  const &{ lastError: actionError, createShare, joinShare } = useShares({
    poll: false,
  });
  const &{ mounts, mountsLoading, mountsError } = useMounts();
  const &{ refreshTickets, revokeIssuedTicket } = useTickets({ poll: false });
  const &{
    peersError: peersActionError,
    trustPeers,
    refreshTrustPeers,
    revokePeer,
    renamePeer,
    setNewSpaceDefault,
    revokeTrustBundle,
  } = usePeers({
    poll: false,
  });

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

  // Only the two tabs that read the summary keep its polls running; a user
  // sitting on Settings should not pay for a folder sweep.
  effect(() => {
    setSummaryActive(activeTab === "status" || activeTab === "network");
  });

  // The peers tab and the create dialog both read the per-peer trust view: the granted Spaces,
  // their bundles and which devices a new Space is granted to automatically.
  effect(() => {
    if (activeTab === "people" || activeTab === "status") {
      void refreshTrustPeers();
    }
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
    await refreshSummary();
    createModalOpen = false;
    activeTab = "folders";
  }

  async function onJoin(ticket: string, rootPath?: string) {
    await joinShare(ticket, rootPath);
    await apiQueryClient.invalidateQueries({
      queryKey: [...queryKeys.mounts()],
    });
    await refreshTickets();
    await refreshSummary();
    activeTab = "shared";
  }

  <div class="min-h-screen">
    <AppHeader
      {isNavOpen}
      onToggleNav={toggleNav}
      onShare={() => {
        createModalOpen = true;
      }}
      onJoin={() => {
        joinModalOpen = true;
      }}
      {nodeInfo}
      menuButtonRef={(el: HTMLButtonElement | null) => {
        menuButtonEl = el;
      }}
    />

    <PrimaryActionFab
      onShare={() => {
        createModalOpen = true;
      }}
      onJoin={() => {
        joinModalOpen = true;
      }}
    />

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
          if (pageError(sharesError, actionError)) {
            <ErrorDisplay error={pageError(sharesError, actionError)} />
          }

          if (activeTab === "status") {
            <OverviewTab
              shares={orderedShares}
              {nodeInfo}
              {nodeInfoError}
              {issuedTickets}
              {queue}
              {peersByShare}
              {lastSyncedAt}
              onShowAllFolders={() => {
                activeTab = "folders";
              }}
              onOpenFolder={(shareId) => {
                selectedShareId = shareId;
              }}
              onShowInvites={() => {
                activeTab = "links";
              }}
              onShowNetwork={() => {
                activeTab = "network";
              }}
              onShareFolder={() => {
                createModalOpen = true;
              }}
              onAddFromLink={() => {
                joinModalOpen = true;
              }}
            />
            <div data-testid="ActivityCard" class="xl:hidden">
              <ActivityStream {activity} {activityError} />
            </div>
          }

          if (activeTab === "folders") {
            <ShareList
              {shares}
              lastError={pageError(sharesError, actionError)}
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
              {trustPeers}
              shareNames={Object.fromEntries(
                shares.filter((share) => (share.name ?? "").length > 0).map(
                  (share) => [share.id, share.name as string],
                ),
              )}
              peersError={peersError ?? peersActionError}
              onRevokePeer={async (peerId: string) => {
                await revokePeer(peerId);
                await refreshSummaryPeers();
              }}
              onRenamePeer={async (peerId: string, label: string | null) => {
                await renamePeer(peerId, label);
                await refreshSummaryPeers();
              }}
              onSetNewSpaceDefault={setNewSpaceDefault}
              onRevokeBundle={revokeTrustBundle}
            />
          }

          if (activeTab === "network") {
            <NetworkView
              shares={orderedShares}
              {joinedTickets}
              {activity}
              {peersByShare}
              {progressByShare}
              onOpenFolder={(shareId) => {
                selectedShareId = shareId;
              }}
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
      autoGrantPeers={trustPeers.filter((row) => row.includeInNewSpaces).map((
        row,
      ) => {
        const peer = peers.find((entry) => entry.peerId === row.granteeNodeId);
        return peer?.displayName ?? shortPeerId(row.granteeNodeId);
      })}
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
          refreshSummary();
        }}
      />
    }
  </div>
}
