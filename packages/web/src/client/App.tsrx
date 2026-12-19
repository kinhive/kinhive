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

export function App() @{
  // `useHomeSummary` owns every home-page poll (folder list, node, peers,
  // activity, invites and the per-folder sweep), so the per-domain hooks run
  // with `poll: false` and keep only their mutations.
  const summary = useHomeSummary();
  const sharesHook = useShares({ poll: false });
  const mountsHook = useMounts();
  const ticketsHook = useTickets({ poll: false });
  const peersHook = usePeers({ poll: false });

  const refreshSummary = summary.refresh;
  const refreshSummaryPeers = summary.refreshPeers;
  const setSummaryActive = summary.setActive;
  const { createShare, joinShare } = sharesHook;
  const { refreshTickets, revokeIssuedTicket } = ticketsHook;
  const {
    refreshTrustPeers,
    revokePeer,
    renamePeer,
    setNewSpaceDefault,
    revokeTrustBundle,
  } = peersHook;

  const shares = track(() => summary.shares);
  const orderedShares = track(() => summary.orderedShares);
  const sharesError = track(() => summary.sharesError);
  const nodeInfo = track(() => summary.nodeInfo);
  const nodeInfoError = track(() => summary.nodeInfoError);
  const activity = track(() => summary.activity);
  const activityError = track(() => summary.activityError);
  const peers = track(() => summary.peers);
  const peersLoading = track(() => summary.peersLoading);
  const peersError = track(() => summary.peersError);
  const issuedTickets = track(() => summary.issuedTickets);
  const joinedTickets = track(() => summary.joinedTickets);
  const ticketsError = track(() => summary.ticketsError);
  const peersByShare = track(() => summary.peersByShare);
  const progressByShare = track(() => summary.progressByShare);
  const queue = track(() => summary.queue);
  const lastSyncedAt = track(() => summary.lastSyncedAt);

  const actionError = track(() => sharesHook.lastError);
  const mounts = track(() => mountsHook.mounts);
  const mountsLoading = track(() => mountsHook.mountsLoading);
  const mountsError = track(() => mountsHook.mountsError);
  const trustPeers = track(() => peersHook.trustPeers);
  const peersActionError = track(() => peersHook.peersError);
  const peersTabError = track(() => peersError.value ?? peersActionError.value);
  const pageErrorText = track(() =>
    pageError(sharesError.value, actionError.value),
  );
  const autoGrantPeers = track(() =>
    trustPeers.value
      .filter((row) => row.includeInNewSpaces)
      .map((row) => {
        const peer = peers.value.find(
          (entry) => entry.peerId === row.granteeNodeId,
        );
        return peer?.displayName ?? shortPeerId(row.granteeNodeId);
      }),
  );
  const shareNames = track(() =>
    Object.fromEntries(
      shares.value
        .filter((share) => (share.name ?? "").length > 0)
        .map((share) => [share.id, share.name as string]),
    ),
  );

  const activeTab = track<WorkspaceTab>("status");
  const selectedShareId = track<string | null>(null);
  const activeShareId = track(() => selectedShareId.value ?? "");
  const createModalOpen = track(false);
  const joinModalOpen = track(false);
  const isNavOpen = track(false);
  const menuButtonEl = track<HTMLButtonElement | null>(null);
  const mainEl = track<HTMLElement | null>(null);

  function toggleNav() {
    isNavOpen.value = !isNavOpen.value;
  }

  function closeNav() {
    isNavOpen.value = false;
    menuButtonEl.value?.focus();
  }

  effect(() => {
    mainEl.value?.toggleAttribute("inert", isNavOpen.value);
  });

  // Only the two tabs that read the summary keep its polls running; a user
  // sitting on Settings should not pay for a folder sweep.
  effect(() => {
    setSummaryActive(
      activeTab.value === "status" || activeTab.value === "network",
    );
  });

  // The peers tab and the create dialog both read the per-peer trust view: the granted Spaces,
  // their bundles and which devices a new Space is granted to automatically.
  effect(() => {
    if (activeTab.value === "people" || activeTab.value === "status") {
      void refreshTrustPeers();
    }
  });

  effect(() => {
    const query = window.matchMedia("(min-width: 1024px)");
    const resetDrawer = () => {
      isNavOpen.value = false;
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
    createModalOpen.value = false;
    activeTab.value = "folders";
  }

  async function onJoin(ticket: string, rootPath?: string) {
    await joinShare(ticket, rootPath);
    await apiQueryClient.invalidateQueries({
      queryKey: [...queryKeys.mounts()],
    });
    await refreshTickets();
    await refreshSummary();
    activeTab.value = "shared";
  }

  <div class="min-h-screen">
    <AppHeader
      isNavOpen={isNavOpen}
      onToggleNav={toggleNav}
      onShare={() => {
        createModalOpen.value = true;
      }}
      onJoin={() => {
        joinModalOpen.value = true;
      }}
      nodeInfo={nodeInfo}
      menuButtonRef={(el: HTMLButtonElement | null) => {
        menuButtonEl.value = el;
      }}
    />

    <PrimaryActionFab
      onShare={() => {
        createModalOpen.value = true;
      }}
      onJoin={() => {
        joinModalOpen.value = true;
      }}
    />

    <div class="max-w-350 mx-auto p-4 md:p-8 flex flex-col lg:flex-row lg:items-start gap-4 md:gap-6 xl:min-h-[calc(100vh-140px)]">
      <AppNav
        items={NAV_ITEMS}
        active={activeTab}
        isOpen={isNavOpen}
        onSelect={(tab) => {
          activeTab.value = tab;
        }}
        onClose={closeNav}
      />

      <main
        ref={(el: HTMLElement | null) => {
          mainEl.value = el;
        }}
        class="flex-1 min-w-0 flex items-start gap-4 md:gap-6"
      >
        <section class="flex-1 min-w-0 max-w-[960px] space-y-3">
          @if (pageErrorText.value) {
            <ErrorDisplay error={pageErrorText} />
          }

          @if (activeTab.value === "status") {
            <>
              <OverviewTab
                shares={orderedShares}
                nodeInfo={nodeInfo}
                nodeInfoError={nodeInfoError}
                issuedTickets={issuedTickets}
                queue={queue}
                peersByShare={peersByShare}
                lastSyncedAt={lastSyncedAt}
                onShowAllFolders={() => {
                  activeTab.value = "folders";
                }}
                onOpenFolder={(shareId) => {
                  selectedShareId.value = shareId;
                }}
                onShowInvites={() => {
                  activeTab.value = "links";
                }}
                onShowNetwork={() => {
                  activeTab.value = "network";
                }}
                onShareFolder={() => {
                  createModalOpen.value = true;
                }}
                onAddFromLink={() => {
                  joinModalOpen.value = true;
                }}
              />
              <div data-testid="ActivityCard" class="xl:hidden">
                <ActivityStream
                  activity={activity}
                  activityError={activityError}
                />
              </div>
            </>
          }

          @if (activeTab.value === "folders") {
            <ShareList
              shares={shares}
              lastError={pageErrorText}
              onSelectShare={(shareId) => {
                selectedShareId.value = shareId;
              }}
            />
          }

          @if (activeTab.value === "links") {
            <TicketsTab
              issuedTickets={issuedTickets}
              ticketsError={ticketsError}
              shares={shares}
              onRevokeTicket={revokeIssuedTicket}
            />
          }

          @if (activeTab.value === "shared") {
            <SharedWithMeTab
              joinedTickets={joinedTickets}
              ticketsError={ticketsError}
            />
          }

          @if (activeTab.value === "people") {
            <PeersTab
              peers={peers}
              peersLoading={peersLoading}
              trustPeers={trustPeers}
              shareNames={shareNames}
              peersError={peersTabError}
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

          @if (activeTab.value === "network") {
            <NetworkView
              shares={orderedShares}
              joinedTickets={joinedTickets}
              activity={activity}
              peersByShare={peersByShare}
              progressByShare={progressByShare}
              onOpenFolder={(shareId) => {
                selectedShareId.value = shareId;
              }}
            />
          }

          @if (activeTab.value === "storage") {
            <SettingsTab
              mounts={mounts}
              mountsLoading={mountsLoading}
              mountsError={mountsError}
            />
          }
        </section>

        <div
          data-testid="ActivityRail"
          class="hidden xl:block w-[320px] shrink-0"
        >
          <ActivityStream activity={activity} activityError={activityError} />
        </div>
      </main>
    </div>

    <CreateShareForm
      isOpen={createModalOpen}
      mounts={mounts}
      autoGrantPeers={autoGrantPeers}
      onClose={() => {
        createModalOpen.value = false;
      }}
      onCreateShare={onCreate}
      onPickPath={pickPath}
    />

    <CommandPalette
      onNavigate={(tab) => {
        activeTab.value = tab;
      }}
      onOpenCreate={() => {
        createModalOpen.value = true;
      }}
      onOpenJoin={() => {
        joinModalOpen.value = true;
      }}
    />

    <JoinShareForm
      isOpen={joinModalOpen}
      mounts={mounts}
      onClose={() => {
        joinModalOpen.value = false;
      }}
      onJoinShare={onJoin}
      onPickPath={pickPath}
    />

    @if (selectedShareId.value) {
      <ShareDetails
        shareId={activeShareId}
        mounts={mounts}
        onClose={() => {
          selectedShareId.value = null;
        }}
        onTicketIssued={refreshTickets}
        onShareRemoved={() => {
          selectedShareId.value = null;
          refreshSummary();
        }}
      />
    }
  </div>
}
