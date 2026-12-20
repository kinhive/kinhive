import { track, effect } from "ripple";
import { apiDataClient } from "../api-data.mts";
import { apiRestClient } from "../api-rest.mts";
import type {
  ConflictResolveInput,
  InviteListItem,
  MountInfo,
  OutgoingTrustGrant,
  Share,
  SharePeer,
  SyncConflictRecord,
  SyncProgress,
} from "../api-contracts.mts";
import { startPolling } from "../utils/polling.mts";
import { t, tf } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";
import { Modal } from "./Modal.tsrx";
import { ShareSyncStatus } from "./ShareSyncStatus.tsrx";
import { SharePeerList } from "./SharePeerList.tsrx";
import { ShareConflictsPanel } from "./ShareConflictsPanel.tsrx";
import { SelectionTreePanel } from "./SelectionTreePanel.tsrx";
import {
  ShareTicketsPanel,
  type TicketIssueRequest,
} from "./ShareTicketsPanel.tsrx";
import type { SpaceTrustValues } from "./SpaceTrustControls.tsrx";
import type { ShareSelection } from "../api-contracts.mts";

const TERMINAL_PHASES = new Set(["completed", "error"]);

/**
 * Share detail panel for one Space: tickets, peers.value, conflicts.value and sync status.
 *
 * Owns the server state and the API calls; the ticket.value form, the peer list and
 * the conflict list are presentational child components that report the action
 * the user chose and leave the request to this component. Sync progress is
 * polled while a transfer is active, and server data is fetched per open and
 * not cached here.
 */
export function ShareDetails({
  shareId,
  mounts,
  onClose,
  onShareRemoved,
  onTicketIssued,
}: {
  shareId: Reactive<string>;
  mounts: Reactive<MountInfo[]>;
  onClose: () => void;
  onShareRemoved?: () => void;
  onTicketIssued?: () => void | Promise<void>;
}) @{
  const share = track<Share | null>(null);
  const loading = track(true);
  const error = track<string | null>(null);
  const ticket = track<string>("");
  const copiedTicket = track(false);
  const copiedFolderId = track(false);
  const syncProgress = track<SyncProgress | null>(null);
  const peers = track<SharePeer[]>([]);
  const conflicts = track<SyncConflictRecord[]>([]);
  const invites = track<InviteListItem[]>([]);
  const revokingInviteId = track<string | null>(null);
  const issuing = track(false);
  const modalTitle = track(() => share.value?.name || t("details.title"));
  const modalBusy = track(() => issuing.value || removing.value);
  let peerLoadSeq = 0;
  const showRemoveConfirm = track(false);
  const showPurgeConfirm = track(false);
  const removing = track(false);
  const trustCapsByPeer = track<Record<string, SpaceTrustValues>>({});
  const trustBusyPeerId = track<string | null>(null);
  const selection = track<ShareSelection | null>(null);
  const selectionDraft = track<string>("");
  const selectionSaving = track(false);
  const selectionNotice = track<string | null>(null);

  async function loadPeers() {
    const seq = ++peerLoadSeq;
    try {
      const nextPeers = await apiDataClient.listSharePeers(read(shareId));
      if (seq === peerLoadSeq) {
        peers.value = nextPeers;
      }
    } catch {
      if (seq === peerLoadSeq) {
        peers.value = [];
      }
    }
  }

  async function loadTrustCaps() {
    try {
      const grants =
        (await apiDataClient.listTrustGrants()) as OutgoingTrustGrant[];
      trustCapsByPeer.value = grants
        .filter((grant) => grant.spaceId === read(shareId))
        .reduce<Record<string, SpaceTrustValues>>((acc, grant) => {
          acc[grant.granteeNodeId] = {
            canDiscover: grant.canDiscover,
            canSyncFrom: grant.canSyncFrom,
          };
          return acc;
        }, {});
    } catch {
      // Trust caps are optional UI — silently fall back to empty.
    }
  }

  async function changeTrustCaps(peerId: string, next: SpaceTrustValues) {
    const previous = trustCapsByPeer.value[peerId];
    // Optimistic update for snappy UI.
    trustCapsByPeer.value = { ...trustCapsByPeer.value, [peerId]: next };
    trustBusyPeerId.value = peerId;
    error.value = null;
    try {
      const noneGranted = !next.canDiscover && !next.canSyncFrom;
      if (noneGranted) {
        await apiDataClient.revokeTrust({
          granteeNodeId: peerId,
          spaceId: read(shareId),
        });
        const { [peerId]: _omit, ...rest } = trustCapsByPeer.value;
        trustCapsByPeer.value = rest;
      } else {
        await apiDataClient.grantTrust({
          granteeNodeId: peerId,
          spaceId: read(shareId),
          canDiscover: next.canDiscover,
          canSyncFrom: next.canSyncFrom,
        });
      }
    } catch (e) {
      error.value = (e as Error).message;
      // Roll back on failure.
      if (previous) {
        trustCapsByPeer.value = {
          ...trustCapsByPeer.value,
          [peerId]: previous,
        };
      } else {
        const { [peerId]: _omit, ...rest } = trustCapsByPeer.value;
        trustCapsByPeer.value = rest;
      }
    } finally {
      trustBusyPeerId.value = null;
    }
  }

  async function loadConflicts() {
    try {
      conflicts.value = await apiDataClient.listShareConflicts(read(shareId));
    } catch {
      conflicts.value = [];
    }
  }

  async function loadSelection() {
    try {
      const next = await apiDataClient.getShareSelection(read(shareId));
      selection.value = next;
      selectionDraft.value = next.text;
    } catch {
      // A joined Space whose root is not materialized yet has no selection to
      // read; the pane states that instead of this component inventing a file.
      selection.value = null;
      selectionDraft.value = "";
    }
  }

  async function saveSelection() {
    if (selectionSaving.value) return;
    selectionSaving.value = true;
    selectionNotice.value = null;
    error.value = null;
    try {
      const res = await apiDataClient.putShareSelection(read(shareId), {
        text: selectionDraft.value,
      });
      selection.value = res.selection;
      selectionDraft.value = res.selection.text;
      const first = [...res.newlySelected, ...res.newlyDeselected].slice(0, 3);
      selectionNotice.value = [
        tf("selection.saved", {
          selected: res.newlySelected.length,
          deselected: res.newlyDeselected.length,
        }),
        first.length > 0
          ? tf("selection.savedPaths", { paths: first.join(", ") })
          : "",
      ]
        .filter((part) => part !== "")
        .join(" ");
    } catch (e) {
      error.value = (e as Error).message;
    } finally {
      selectionSaving.value = false;
    }
  }

  async function resolveConflict(
    relativePath: string,
    kind: ConflictResolveInput["kind"],
    strategy: ConflictResolveInput["strategy"],
  ) {
    try {
      await apiDataClient.resolveConflict({
        shareId: read(shareId),
        relativePath,
        kind,
        strategy,
      });
    } catch (e) {
      error.value = (e as Error).message;
    } finally {
      await loadConflicts();
    }
  }

  async function resolveAllConflicts(
    strategy: ConflictResolveInput["strategy"],
  ) {
    try {
      await apiDataClient.resolveAllConflicts({
        shareId: read(shareId),
        strategy,
      });
    } catch (e) {
      error.value = (e as Error).message;
    } finally {
      await loadConflicts();
    }
  }

  async function loadShare() {
    loading.value = true;
    error.value = null;
    try {
      const shares = await apiDataClient.listShares();
      share.value = shares.find((s) => s.id === read(shareId)) ?? null;
      // Only a joined (Read) Space mirrors a subset here, so only it carries a
      // download selection.value. Fetching one for an owned Space would ask for a
      // mirror root that cannot exist.
      if (share.value?.capability === "Read") {
        await loadSelection();
      } else {
        selection.value = null;
        selectionDraft.value = "";
      }
    } catch (e) {
      error.value = (e as Error).message;
    } finally {
      loading.value = false;
    }
  }

  async function refreshShareSilent() {
    try {
      const shares = await apiDataClient.listShares();
      share.value = shares.find((s) => s.id === read(shareId)) ?? null;
    } catch (e) {
      error.value = (e as Error).message;
    }
  }

  async function pollSyncProgress() {
    try {
      const progress = await apiDataClient.getShareSyncProgress(read(shareId));
      syncProgress.value = progress;
    } catch {
      // Sync progress is optional until a folder has synced at least once.
    }
  }

  async function revokePeer(peerId: string) {
    try {
      await apiDataClient.revokeSharePeer(peerId, read(shareId));
    } catch (e) {
      error.value = (e as Error).message;
    } finally {
      await loadPeers();
    }
  }

  async function changePeerCapability(
    peerId: string,
    capability: "Read" | "Write",
  ) {
    try {
      await apiDataClient.updatePeerGrant({
        peerId,
        shareId: read(shareId),
        capability,
      });
    } catch (e) {
      error.value = (e as Error).message;
    } finally {
      await loadPeers();
    }
  }

  async function loadInvites() {
    try {
      invites.value = await apiRestClient.listInvites(read(shareId));
    } catch {
      // The invite list is optional detail: the panel stays usable without it.
      invites.value = [];
    }
  }

  async function revokeInvite(entitlementId: string) {
    if (revokingInviteId.value) return;
    revokingInviteId.value = entitlementId;
    error.value = null;
    try {
      await apiDataClient.revokeEntitlement(entitlementId);
    } catch (e) {
      error.value = (e as Error).message;
    } finally {
      revokingInviteId.value = null;
      await loadInvites();
    }
  }

  async function issueTicket(request: TicketIssueRequest) {
    if (issuing.value) return;
    issuing.value = true;
    error.value = null;
    try {
      const res = await apiDataClient.createInvite({
        spaceId: read(shareId),
        linkTtlSecs: request.linkTtlSecs,
        expiresAt: request.expiresAt,
        constraints: request.constraints,
      });
      ticket.value = res.invite;
      await loadInvites();
      await onTicketIssued?.();
    } catch (e) {
      error.value = (e as Error).message;
    } finally {
      issuing.value = false;
    }
  }

  async function copyTicket() {
    if (!ticket.value) return;
    try {
      await navigator.clipboard.writeText(ticket.value);
      copiedTicket.value = true;
      setTimeout(() => {
        copiedTicket.value = false;
      }, 2000);
    } catch (e) {
      console.error("Failed to copy", e);
    }
  }

  async function copyFolderId() {
    try {
      await navigator.clipboard.writeText(share.value?.id || read(shareId));
      copiedFolderId.value = true;
      setTimeout(() => {
        copiedFolderId.value = false;
      }, 2000);
    } catch (e) {
      console.error("Failed to copy", e);
    }
  }

  async function handleRemoveConfirm() {
    await submitRemoval(false);
  }

  async function handlePurgeConfirm() {
    await submitRemoval(true);
  }

  async function submitRemoval(purge: boolean) {
    removing.value = true;
    error.value = null;
    try {
      await apiDataClient.removeShare({ shareId: read(shareId), purge });
      showRemoveConfirm.value = false;
      showPurgeConfirm.value = false;
      removing.value = false;
      if (onShareRemoved) {
        onShareRemoved();
      }
      onClose();
    } catch (e) {
      error.value = (e as Error).message;
      removing.value = false;
    }
  }

  effect(() => {
    loadShare();
    loadPeers();
    loadConflicts();
    loadTrustCaps();
    pollSyncProgress();
    loadInvites();

    const stopFast = startPolling(() => {
      refreshShareSilent();
      loadPeers();
      const p = syncProgress.value;
      if (!p || !TERMINAL_PHASES.has(p.phase)) {
        pollSyncProgress();
      }
    }, 2000);

    const stopConflicts = startPolling(() => {
      loadConflicts();
      loadInvites();
    }, 10000);

    return () => {
      stopFast();
      stopConflicts();
    };
  });

  <Modal
    title={modalTitle}
    isOpen={true}
    onClose={onClose}
    busy={modalBusy}
    wide={true}
  >
    <p class="text-sm text-(--color-text-secondary) mb-4">
      {t("details.intro")}
    </p>

    <div>
      @if (loading.value) {
        <div class="text-center py-12 text-(--color-text-muted)">
          {t("details.loading")}
        </div>
      } @else {
        <div class="space-y-6">
          @if (error.value) {
            <div class="bg-(--color-danger-bg) border border-(--color-danger-border) text-(--color-danger) p-4 rounded-xl text-sm">
              {error.value}
            </div>
          }

          <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
            <div class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4">
              <p class="field-label">{t("details.folderId")}</p>
              <p class="font-mono text-xs text-(--color-text-muted) break-all mt-2">
                {share.value?.id || read(shareId)}
              </p>
              <button class="btn btn-ghost text-xs mt-2" onClick={copyFolderId}>
                {copiedFolderId.value
                  ? t("details.copied")
                  : t("details.copyId")}
              </button>
            </div>
            <div class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4">
              <p class="field-label">{t("details.yourAccess")}</p>
              <p
                class={`text-sm font-bold mt-2 ${
                  share.value?.capability === "Write"
                    ? "text-(--color-success)"
                    : "text-(--color-text-muted)"
                }`}
              >
                {share.value?.capability === "Write"
                  ? t("access.edit")
                  : t("access.view")}
              </p>
            </div>
            <div class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4">
              <p class="field-label">{t("details.localDir")}</p>
              <p class="font-mono text-xs text-(--color-text-muted) break-all mt-2">
                {share.value?.rootPath || t("details.noLocalDir")}
              </p>
            </div>
          </div>

          <ShareSyncStatus progress={syncProgress} />

          <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div
              class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4"
              data-testid="SelectionDownloadPane"
            >
              @if (selection.value) {
                <>
                  <SelectionTreePanel
                    selection={track(() => selection.value as ShareSelection)}
                    draft={selectionDraft}
                    saving={selectionSaving}
                    onDraftChange={(text) => {
                      selectionDraft.value = text;
                      selectionNotice.value = null;
                    }}
                    onSave={saveSelection}
                  />
                  @if (selectionNotice.value) {
                    <p
                      class="text-xs text-(--color-success) mt-2"
                      role="status"
                      data-testid="SelectionSavedNotice"
                    >
                      {selectionNotice.value}
                    </p>
                  }
                </>
              } @else {
                <>
                  <h3 class="text-base font-semibold text-(--color-text-heading)">
                    {t("selection.title")}
                  </h3>
                  <p class="text-sm text-(--color-text-muted) mt-2">
                    {t("selection.download.disabled")}
                  </p>
                </>
              }
            </div>

            <div
              class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4 opacity-60"
              data-testid="SelectionPublishPane"
              aria-disabled="true"
            >
              <h3 class="text-base font-semibold text-(--color-text-heading)">
                {t("selection.publish.title")}
              </h3>
              <p class="text-sm text-(--color-text-muted) mt-2">
                {t("selection.publish.disabled")}
              </p>
            </div>
          </div>

          @if (conflicts.value.length > 0) {
            <ShareConflictsPanel
              conflicts={conflicts}
              onResolve={resolveConflict}
              onResolveAll={resolveAllConflicts}
            />
          }

          <SharePeerList
            peers={peers}
            onRevoke={revokePeer}
            onCapabilityChange={changePeerCapability}
            trustCapsByPeer={trustCapsByPeer}
            trustBusyPeerId={trustBusyPeerId}
            onTrustChange={changeTrustCaps}
          />

          <ShareTicketsPanel
            invites={invites}
            revokingInviteId={revokingInviteId}
            issuing={issuing}
            ticket={ticket}
            onIssue={issueTicket}
            onRevokeInvite={revokeInvite}
          />
        </div>
      }
    </div>

    <div class="flex flex-col-reverse sm:flex-row sm:justify-between gap-3 pt-4 border-t border-(--color-modal-divider)">
      <button
        class="action-primary"
        onClick={copyTicket}
        disabled={!ticket.value}
      >
        {copiedTicket.value ? t("details.copied") : t("details.copyLink")}
      </button>
      <button
        class="action-danger"
        onClick={() => {
          showRemoveConfirm.value = true;
        }}
      >
        {t("details.removeFolder")}
      </button>
      <button
        class="action-danger"
        onClick={() => {
          showPurgeConfirm.value = true;
        }}
      >
        {t("details.purgeFolder")}
      </button>
    </div>

    @if (showPurgeConfirm.value) {
      <Modal
        title={t("details.purgeConfirmTitle")}
        isOpen={true}
        onClose={() => {
          showPurgeConfirm.value = false;
        }}
        busy={removing}
      >
        <p class="text-(--color-text-muted) text-sm mb-4">
          {t("details.purgeConfirmBody")}
        </p>
        <div class="bg-(--color-warning-bg) border border-(--color-warning-border) rounded-lg p-3">
          <p class="text-xs text-(--color-warning)">
            {t("details.purgeConfirmWarn")}
          </p>
        </div>
        <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-3 pt-4">
          <button
            class="action-danger disabled:opacity-50"
            onClick={handlePurgeConfirm}
            disabled={removing.value}
          >
            {removing.value ? t("details.purging") : t("details.purge")}
          </button>
          <button
            class="action-secondary"
            onClick={() => {
              showPurgeConfirm.value = false;
            }}
            disabled={removing.value}
          >
            {t("action.cancel")}
          </button>
        </div>
      </Modal>
    }

    @if (showRemoveConfirm.value) {
      <Modal
        title={t("details.removeConfirmTitle")}
        isOpen={true}
        onClose={() => {
          showRemoveConfirm.value = false;
        }}
        busy={removing}
      >
        <p class="text-(--color-text-muted) text-sm mb-4">
          {t("details.removeConfirmBody")}
        </p>
        <div class="bg-(--color-warning-bg) border border-(--color-warning-border) rounded-lg p-3">
          <p class="text-xs text-(--color-warning)">
            {t("details.removeConfirmWarn")}
          </p>
        </div>
        <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-3 pt-4">
          <button
            class="action-danger disabled:opacity-50"
            onClick={handleRemoveConfirm}
            disabled={removing.value}
          >
            {removing.value ? t("details.removing") : t("details.remove")}
          </button>
          <button
            class="action-secondary"
            onClick={() => {
              showRemoveConfirm.value = false;
            }}
            disabled={removing.value}
          >
            {t("action.cancel")}
          </button>
        </div>
      </Modal>
    }
  </Modal>
}
