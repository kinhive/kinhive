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
 * Share detail panel for one Space: tickets, peers, conflicts and sync status.
 *
 * Owns the server state and the API calls; the ticket form, the peer list and
 * the conflict list are presentational child components that report the action
 * the user chose and leave the request to this component. Sync progress is
 * polled while a transfer is active, and server data is fetched per open and
 * not cached here.
 */
export component ShareDetails(&{
  shareId,
  mounts,
  onClose,
  onShareRemoved,
  onTicketIssued,
}: {
  shareId: string;
  mounts: MountInfo[];
  onClose: () => void;
  onShareRemoved?: () => void;
  onTicketIssued?: () => void | Promise<void>;
}) {
  let &[share] = track<Share | null>(null);
  let &[loading] = track(true);
  let &[error] = track<string | null>(null);
  let &[ticket] = track<string>("");
  let &[copiedTicket] = track(false);
  let &[copiedFolderId] = track(false);
  let &[syncProgress] = track<SyncProgress | null>(null);
  let &[peers] = track<SharePeer[]>([]);
  let &[conflicts] = track<SyncConflictRecord[]>([]);
  let &[invites] = track<InviteListItem[]>([]);
  let &[revokingInviteId] = track<string | null>(null);
  let &[issuing] = track(false);
  let peerLoadSeq = 0;
  let &[showRemoveConfirm] = track(false);
  let &[showPurgeConfirm] = track(false);
  let &[removing] = track(false);
  let &[trustCapsByPeer] = track<Record<string, SpaceTrustValues>>({});
  let &[trustBusyPeerId] = track<string | null>(null);
  let &[selection] = track<ShareSelection | null>(null);
  let &[selectionDraft] = track<string>("");
  let &[selectionSaving] = track(false);
  let &[selectionNotice] = track<string | null>(null);

  async function loadPeers() {
    const seq = ++peerLoadSeq;
    try {
      const nextPeers = await apiDataClient.listSharePeers(shareId);
      if (seq === peerLoadSeq) {
        peers = nextPeers;
      }
    } catch {
      if (seq === peerLoadSeq) {
        peers = [];
      }
    }
  }

  async function loadTrustCaps() {
    try {
      const grants = await apiDataClient.listTrustGrants() as OutgoingTrustGrant[];
      trustCapsByPeer = grants.filter(
        (grant) => grant.spaceId === shareId,
      ).reduce<Record<string, SpaceTrustValues>>((acc, grant) => {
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
    const previous = trustCapsByPeer[peerId];
    // Optimistic update for snappy UI.
    trustCapsByPeer = { ...trustCapsByPeer, [peerId]: next };
    trustBusyPeerId = peerId;
    error = null;
    try {
      const noneGranted = !next.canDiscover && !next.canSyncFrom;
      if (noneGranted) {
        await apiDataClient.revokeTrust({
          granteeNodeId: peerId,
          spaceId: shareId,
        });
        const { [peerId]: _omit, ...rest } = trustCapsByPeer;
        trustCapsByPeer = rest;
      } else {
        await apiDataClient.grantTrust({
          granteeNodeId: peerId,
          spaceId: shareId,
          canDiscover: next.canDiscover,
          canSyncFrom: next.canSyncFrom,
        });
      }
    } catch (e) {
      error = (e as Error).message;
      // Roll back on failure.
      if (previous) {
        trustCapsByPeer = { ...trustCapsByPeer, [peerId]: previous };
      } else {
        const { [peerId]: _omit, ...rest } = trustCapsByPeer;
        trustCapsByPeer = rest;
      }
    } finally {
      trustBusyPeerId = null;
    }
  }

  async function loadConflicts() {
    try {
      conflicts = await apiDataClient.listShareConflicts(shareId);
    } catch {
      conflicts = [];
    }
  }

  async function loadSelection() {
    try {
      const next = await apiDataClient.getShareSelection(shareId);
      selection = next;
      selectionDraft = next.text;
    } catch {
      // A joined Space whose root is not materialized yet has no selection to
      // read; the pane states that instead of this component inventing a file.
      selection = null;
      selectionDraft = "";
    }
  }

  async function saveSelection() {
    if (selectionSaving) return;
    selectionSaving = true;
    selectionNotice = null;
    error = null;
    try {
      const res = await apiDataClient.putShareSelection(shareId, {
        text: selectionDraft,
      });
      selection = res.selection;
      selectionDraft = res.selection.text;
      const first = [...res.newlySelected, ...res.newlyDeselected].slice(0, 3);
      selectionNotice = [tf("selection.saved", {
          selected: res.newlySelected.length,
          deselected: res.newlyDeselected.length,
        }), first.length > 0 ? tf("selection.savedPaths", { paths: first.join(", ") }) : ""].filter((part) => part !== "").join(" ");
    } catch (e) {
      error = (e as Error).message;
    } finally {
      selectionSaving = false;
    }
  }

  async function resolveConflict(
    relativePath: string,
    kind: ConflictResolveInput["kind"],
    strategy: ConflictResolveInput["strategy"],
  ) {
    try {
      await apiDataClient.resolveConflict({
        shareId,
        relativePath,
        kind,
        strategy,
      });
    } catch (e) {
      error = (e as Error).message;
    } finally {
      await loadConflicts();
    }
  }

  async function resolveAllConflicts(strategy: ConflictResolveInput["strategy"]) {
    try {
      await apiDataClient.resolveAllConflicts({ shareId, strategy });
    } catch (e) {
      error = (e as Error).message;
    } finally {
      await loadConflicts();
    }
  }

  async function loadShare() {
    loading = true;
    error = null;
    try {
      const shares = await apiDataClient.listShares();
      share = shares.find((s) => s.id === shareId) ?? null;
      // Only a joined (Read) Space mirrors a subset here, so only it carries a
      // download selection. Fetching one for an owned Space would ask for a
      // mirror root that cannot exist.
      if (share?.capability === "Read") {
        await loadSelection();
      } else {
        selection = null;
        selectionDraft = "";
      }
    } catch (e) {
      error = (e as Error).message;
    } finally {
      loading = false;
    }
  }

  async function refreshShareSilent() {
    try {
      const shares = await apiDataClient.listShares();
      share = shares.find((s) => s.id === shareId) ?? null;
    } catch (e) {
      error = (e as Error).message;
    }
  }

  async function pollSyncProgress() {
    try {
      const progress = await apiDataClient.getShareSyncProgress(shareId);
      syncProgress = progress;
    } catch {
      // Sync progress is optional until a folder has synced at least once.
    }
  }

  async function revokePeer(peerId: string) {
    try {
      await apiDataClient.revokeSharePeer(peerId, shareId);
    } catch (e) {
      error = (e as Error).message;
    } finally {
      await loadPeers();
    }
  }

  async function changePeerCapability(
    peerId: string,
    capability: "Read" | "Write",
  ) {
    try {
      await apiDataClient.updatePeerGrant({ peerId, shareId, capability });
    } catch (e) {
      error = (e as Error).message;
    } finally {
      await loadPeers();
    }
  }

  async function loadInvites() {
    try {
      invites = await apiRestClient.listInvites(shareId);
    } catch {
      // The invite list is optional detail: the panel stays usable without it.
      invites = [];
    }
  }

  async function revokeInvite(entitlementId: string) {
    if (revokingInviteId) return;
    revokingInviteId = entitlementId;
    error = null;
    try {
      await apiDataClient.revokeEntitlement(entitlementId);
    } catch (e) {
      error = (e as Error).message;
    } finally {
      revokingInviteId = null;
      await loadInvites();
    }
  }

  async function issueTicket(request: TicketIssueRequest) {
    if (issuing) return;
    issuing = true;
    error = null;
    try {
      const res = await apiDataClient.createInvite({
        spaceId: shareId,
        linkTtlSecs: request.linkTtlSecs,
        expiresAt: request.expiresAt,
        constraints: request.constraints,
      });
      ticket = res.invite;
      await loadInvites();
      await onTicketIssued?.();
    } catch (e) {
      error = (e as Error).message;
    } finally {
      issuing = false;
    }
  }

  async function copyTicket() {
    if (!ticket) return;
    try {
      await navigator.clipboard.writeText(ticket);
      copiedTicket = true;
      setTimeout(() => {
        copiedTicket = false;
      }, 2000);
    } catch (e) {
      console.error("Failed to copy", e);
    }
  }

  async function copyFolderId() {
    try {
      await navigator.clipboard.writeText(share?.id || shareId);
      copiedFolderId = true;
      setTimeout(() => {
        copiedFolderId = false;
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
    removing = true;
    error = null;
    try {
      await apiDataClient.removeShare({ shareId, purge });
      showRemoveConfirm = false;
      showPurgeConfirm = false;
      removing = false;
      if (onShareRemoved) {
        onShareRemoved();
      }
      onClose();
    } catch (e) {
      error = (e as Error).message;
      removing = false;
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
      const p = syncProgress;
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
    title={share?.name || t("details.title")}
    isOpen={true}
    {onClose}
    busy={issuing || removing}
    wide={true}
  >
    <p class="text-sm text-(--color-text-secondary) mb-4">
      {t("details.intro")}
    </p>

    <div>
      if (loading) {
        <div class="text-center py-12 text-(--color-text-muted)">
          {t("details.loading")}
        </div>
      } else {
        <div class="space-y-6">
          if (error) {
            <div
              class="bg-(--color-danger-bg) border border-(--color-danger-border) text-(--color-danger) p-4 rounded-xl text-sm"
            >
              {error}
            </div>
          }

          <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
            <div
              class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4"
            >
              <p class="field-label">{t("details.folderId")}</p>
              <p
                class="font-mono text-xs text-(--color-text-muted) break-all mt-2"
              >
                {share?.id || shareId}
              </p>
              <button class="btn btn-ghost text-xs mt-2" onClick={copyFolderId}>
                {copiedFolderId ? t("details.copied") : t("details.copyId")}
              </button>
            </div>
            <div
              class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4"
            >
              <p class="field-label">{t("details.yourAccess")}</p>
              <p
                class={`text-sm font-bold mt-2 ${
                  share?.capability === "Write"
                    ? "text-(--color-success)"
                    : "text-(--color-text-muted)"
                }`}
              >
                {share?.capability === "Write"
                  ? t("access.edit")
                  : t("access.view")}
              </p>
            </div>
            <div
              class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4"
            >
              <p class="field-label">{t("details.localDir")}</p>
              <p
                class="font-mono text-xs text-(--color-text-muted) break-all mt-2"
              >
                {share?.rootPath || t("details.noLocalDir")}
              </p>
            </div>
          </div>

          <ShareSyncStatus progress={syncProgress} />

          <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div
              class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4"
              data-testid="SelectionDownloadPane"
            >
              if (selection) {
                <SelectionTreePanel
                  {selection}
                  draft={selectionDraft}
                  saving={selectionSaving}
                  onDraftChange={(text) => {
                    selectionDraft = text;
                    selectionNotice = null;
                  }}
                  onSave={saveSelection}
                />
                if (selectionNotice) {
                  <p
                    class="text-xs text-(--color-success) mt-2"
                    role="status"
                    data-testid="SelectionSavedNotice"
                  >
                    {selectionNotice}
                  </p>
                }
              } else {
                <h3 class="text-base font-semibold text-(--color-text-heading)">
                  {t("selection.title")}
                </h3>
                <p class="text-sm text-(--color-text-muted) mt-2">
                  {t("selection.download.disabled")}
                </p>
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

          if (conflicts.length > 0) {
            <ShareConflictsPanel
              {conflicts}
              onResolve={resolveConflict}
              onResolveAll={resolveAllConflicts}
            />
          }

          <SharePeerList
            {peers}
            onRevoke={revokePeer}
            onCapabilityChange={changePeerCapability}
            {trustCapsByPeer}
            {trustBusyPeerId}
            onTrustChange={changeTrustCaps}
          />

          <ShareTicketsPanel
            {invites}
            {revokingInviteId}
            {issuing}
            {ticket}
            onIssue={issueTicket}
            onRevokeInvite={revokeInvite}
          />
        </div>
      }
    </div>

    <div
      class="flex flex-col-reverse sm:flex-row sm:justify-between gap-3 pt-4 border-t border-(--color-modal-divider)"
    >
      <button class="action-primary" onClick={copyTicket} disabled={!ticket}>
        {copiedTicket ? t("details.copied") : t("details.copyLink")}
      </button>
      <button
        class="action-danger"
        onClick={() => {
          showRemoveConfirm = true;
        }}
      >
        {t("details.removeFolder")}
      </button>
      <button
        class="action-danger"
        onClick={() => {
          showPurgeConfirm = true;
        }}
      >
        {t("details.purgeFolder")}
      </button>
    </div>

    if (showPurgeConfirm) {
      <Modal
        title={t("details.purgeConfirmTitle")}
        isOpen={true}
        onClose={() => {
          showPurgeConfirm = false;
        }}
        busy={removing}
      >
        <p class="text-(--color-text-muted) text-sm mb-4">
          {t("details.purgeConfirmBody")}
        </p>
        <div
          class="bg-(--color-warning-bg) border border-(--color-warning-border) rounded-lg p-3"
        >
          <p class="text-xs text-(--color-warning)">
            {t("details.purgeConfirmWarn")}
          </p>
        </div>
        <div
          class="flex flex-col-reverse sm:flex-row sm:justify-end gap-3 pt-4"
        >
          <button
            class="action-danger disabled:opacity-50"
            onClick={handlePurgeConfirm}
            disabled={removing}
          >
            {removing ? t("details.purging") : t("details.purge")}
          </button>
          <button
            class="action-secondary"
            onClick={() => {
              showPurgeConfirm = false;
            }}
            disabled={removing}
          >
            {t("action.cancel")}
          </button>
        </div>
      </Modal>
    }

    if (showRemoveConfirm) {
      <Modal
        title={t("details.removeConfirmTitle")}
        isOpen={true}
        onClose={() => {
          showRemoveConfirm = false;
        }}
        busy={removing}
      >
        <p class="text-(--color-text-muted) text-sm mb-4">
          {t("details.removeConfirmBody")}
        </p>
        <div
          class="bg-(--color-warning-bg) border border-(--color-warning-border) rounded-lg p-3"
        >
          <p class="text-xs text-(--color-warning)">
            {t("details.removeConfirmWarn")}
          </p>
        </div>
        <div
          class="flex flex-col-reverse sm:flex-row sm:justify-end gap-3 pt-4"
        >
          <button
            class="action-danger disabled:opacity-50"
            onClick={handleRemoveConfirm}
            disabled={removing}
          >
            {removing ? t("details.removing") : t("details.remove")}
          </button>
          <button
            class="action-secondary"
            onClick={() => {
              showRemoveConfirm = false;
            }}
            disabled={removing}
          >
            {t("action.cancel")}
          </button>
        </div>
      </Modal>
    }
  </Modal>
}
