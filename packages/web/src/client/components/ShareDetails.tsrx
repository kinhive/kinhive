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
  TicketConstraint,
  TicketStatus,
} from "../api-contracts.mts";
import {
  DEFAULT_LINK_TTL_SECS,
  LINK_TTL_CHOICES_SECS,
  accessExpiresAt,
  defaultAccessEnd,
  inviteLifetimeLabels,
  inviteStatusKey,
  linkOutlivesAccess,
  revokeActionKey,
} from "../invite-lifetime.mts";
import { startPolling } from "../utils/polling.mts";
import { t, tf } from "../i18n/index.mts";
import { Modal } from "./Modal.tsrx";
import { ShareSyncStatus } from "./ShareSyncStatus.tsrx";
import { SharePeerList } from "./SharePeerList.tsrx";
import type { SpaceTrustValues } from "./SpaceTrustControls.tsrx";

const TERMINAL_PHASES = new Set(["completed", "error"]);

type ReuseMode = "single" | "reusable" | "limited";

/**
 * Share detail panel for one Space: tickets, peers, conflicts and sync status.
 *
 * Owns local form/selection state and polls sync progress while a transfer is
 * active; server data is fetched per open and not cached here. Ticket and peer
 * sections are delegated to their child components, and mutations go through
 * the API client.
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
  let &[reuseMode] = track<ReuseMode>("single");
  let &[maxUses] = track(5);
  let &[linkTtlSecs] = track(DEFAULT_LINK_TTL_SECS);
  let &[noAccessTerm] = track(false);
  let &[accessEnd] = track(defaultAccessEnd());
  let &[invites] = track<InviteListItem[]>([]);
  let &[revokingInviteId] = track<string | null>(null);
  let &[issuing] = track(false);
  let peerLoadSeq = 0;
  let &[showRemoveConfirm] = track(false);
  let &[showPurgeConfirm] = track(false);
  let &[removing] = track(false);
  let &[trustCapsByPeer] = track<Record<string, SpaceTrustValues>>({});
  let &[trustBusyPeerId] = track<string | null>(null);

  function accessDeadlineLocal(): string | null {
    return noAccessTerm ? null : accessEnd;
  }

  function buildConstraints(): TicketConstraint[] {
    const constraints: TicketConstraint[] = [];

    if (reuseMode === "single") {
      constraints.push({ type: "max_uses", max: 1 });
    } else if (reuseMode === "limited") {
      constraints.push({ type: "max_uses", max: Math.max(2, maxUses) });
    }

    const deadline = accessDeadlineLocal();
    if (deadline) {
      const durationSecs = Math.max(
        1,
        Math.floor((new Date(deadline).getTime() - Date.now()) / 1000),
      );
      constraints.push({ type: "expires_after", durationSecs });
    }

    return constraints;
  }

  function linkTooLong(): boolean {
    return linkOutlivesAccess(Date.now(), linkTtlSecs, accessDeadlineLocal());
  }

  function inviteStatusClass(status: TicketStatus): string {
    switch (status) {
      case "pending":
        return "bg-(--color-success-bg) text-(--color-success) border-(--color-success-border)";
      case "claimed":
        return "bg-(--color-secondary-bg) text-(--color-text-nav) border-(--color-border-strong)";
      default:
        return "bg-(--color-danger-bg) text-(--color-danger) border-(--color-danger-border)";
    }
  }

  function inviteDetailLine(invite: InviteListItem): string {
    const labels = inviteLifetimeLabels(invite);
    const parts: string[] = [];
    if (labels.link) {
      parts.push(tf("details.inviteLinkExpires", { date: labels.link }));
    }
    if (labels.access) {
      parts.push(tf("details.inviteAccessExpires", { date: labels.access }));
    }
    return parts.join(" · ");
  }

  function revokeActionLabel(invite: InviteListItem): string {
    const key = revokeActionKey(invite.status, invite.bound);
    return key ? t(key) : "";
  }

  function constraintBadges(): string[] {
    const linkEnd = new Date(Date.now() + linkTtlSecs * 1000);
    const badges = [
      reuseMode === "single"
        ? t("reuse.single")
        : reuseMode === "limited"
          ? tf("details.badgeUsesMax", { count: Math.max(2, maxUses) })
          : t("reuse.reusable"),
      tf("details.badgeLinkExpires", { date: linkEnd.toLocaleString() }),
    ];

    badges.push(
      noAccessTerm || !accessEnd
        ? t("details.badgeNoAccessTerm")
        : tf("details.badgeAccessExpires", {
            date: new Date(accessEnd).toLocaleString(),
          }),
    );

    return badges;
  }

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

  async function generateTicket() {
    if (issuing) return;
    if (linkTooLong()) {
      error = t("details.linkOutlivesAccess");
      return;
    }
    issuing = true;
    error = null;
    try {
      const constraints = buildConstraints();
      const expiresAtValue = accessExpiresAt(accessDeadlineLocal());
      const res = await apiDataClient.createInvite({
        spaceId: shareId,
        linkTtlSecs,
        expiresAt: expiresAtValue,
        constraints,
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

          if (conflicts.length > 0) {
            <div>
              <div class="mb-3">
                <div class="text-(--color-danger) mb-1 font-semibold">
                  {`${conflicts.length} ${
                    conflicts.length === 1
                      ? t("conflict.one")
                      : t("conflict.many")
                  }`}
                </div>
                <p class="text-xs text-(--color-text-muted)">
                  {t("details.conflictsIntro")}
                </p>
                if (conflicts.length > 1) {
                  <div class="flex gap-2 mt-2">
                    <button
                      class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                      onClick={() => resolveAllConflicts("keep_local")}
                    >
                      {t("details.resolveAllLocal")}
                    </button>
                    <button
                      class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                      onClick={() => resolveAllConflicts("keep_remote")}
                    >
                      {t("details.resolveAllRemote")}
                    </button>
                  </div>
                }
              </div>
              <ul class="space-y-2">
                for (const c of conflicts; key c.relativePath) {
                  <li
                    class="bg-(--color-danger-bg) border border-(--color-danger-border) rounded-xl p-3 text-sm"
                  >
                    <div class="flex items-start justify-between gap-2">
                      <div class="min-w-0">
                        <p
                          class="font-mono text-xs text-(--color-text-heading) break-all"
                        >
                          {c.relativePath}
                        </p>
                        <p class="text-xs text-(--color-text-muted) mt-1">
                          {c.details}
                        </p>
                        <p class="text-xs text-(--color-text-muted) mt-1">
                          {tf("details.conflictTimes", {
                            created: new Date(c.createdAt).toLocaleString(),
                            updated: new Date(c.updatedAt).toLocaleString(),
                          })}
                        </p>
                      </div>
                      <span
                        class="px-2 py-0.5 rounded text-[10px] font-bold border bg-(--color-danger-bg) text-(--color-danger) border-(--color-danger-border) shrink-0"
                      >
                        {c.kind}
                      </span>
                    </div>
                    <div class="flex gap-2 mt-2">
                      <button
                        class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                        onClick={() => resolveConflict(
                          c.relativePath,
                          c.kind,
                          "keep_local",
                        )}
                      >
                        {t("details.keepLocal")}
                      </button>
                      <button
                        class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                        onClick={() => resolveConflict(
                          c.relativePath,
                          c.kind,
                          "keep_remote",
                        )}
                      >
                        {t("details.keepRemote")}
                      </button>
                      <button
                        class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                        onClick={() => resolveConflict(
                          c.relativePath,
                          c.kind,
                          "keep_both",
                        )}
                      >
                        {t("details.keepBoth")}
                      </button>
                    </div>
                  </li>
                }
              </ul>
            </div>
          }

          <SharePeerList
            {peers}
            onRevoke={revokePeer}
            onCapabilityChange={changePeerCapability}
            {trustCapsByPeer}
            {trustBusyPeerId}
            onTrustChange={changeTrustCaps}
          />

          <div>
            <div class="mb-3">
              <div class="text-(--color-text-secondary) mb-1 font-semibold">
                {t("details.createLink")}
              </div>
              <p class="text-xs text-(--color-text-muted)">
                {t("details.createLinkIntro")}
              </p>
            </div>
            <div
              class="bg-(--color-modal-inset) border border-(--color-modal-divider) rounded-xl p-4 space-y-4"
            >
              <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
                <label class="space-y-1">
                  <span class="field-label">{t("details.reuse")}</span>
                  <select
                    class="field-input"
                    value={reuseMode}
                    onInput={(e) => {
                      reuseMode =
                        (e.target as HTMLSelectElement).value as ReuseMode;
                    }}
                    disabled={issuing}
                  >
                    <option value="single">{t("reuse.single")}</option>
                    <option value="reusable">{t("reuse.reusable")}</option>
                    <option value="limited">{t("reuse.limited")}</option>
                  </select>
                </label>
                if (reuseMode === "limited") {
                  <label class="space-y-1">
                    <span class="field-label">{t("details.useLimit")}</span>
                    <input
                      class="field-input"
                      type="number"
                      min="2"
                      max="10000"
                      value={String(maxUses)}
                      onInput={(e) => {
                        maxUses = Number(
                          (e.target as HTMLInputElement).value,
                        ) ||
                          5;
                      }}
                      disabled={issuing}
                    />
                  </label>
                }
                <label class="space-y-1">
                  <span class="field-label">{t("details.linkLifetime")}</span>
                  <select
                    class="field-input"
                    value={String(linkTtlSecs)}
                    onInput={(e) => {
                      linkTtlSecs = Number(
                        (e.target as HTMLSelectElement).value,
                      );
                    }}
                    disabled={issuing}
                  >
                    for (const ttl of LINK_TTL_CHOICES_SECS; key ttl) {
                      <option value={String(ttl)}>
                        {tf("details.linkTtlHours", { count: ttl / 3600 })}
                      </option>
                    }
                  </select>
                </label>
              </div>

              <div class="grid grid-cols-1 md:grid-cols-2 gap-3 items-end">
                <label
                  class="flex items-center gap-2 text-sm text-(--color-text-primary)"
                >
                  <input
                    type="checkbox"
                    checked={noAccessTerm}
                    onInput={(e) => {
                      noAccessTerm = (e.target as HTMLInputElement).checked;
                    }}
                    disabled={issuing}
                  />
                  <span>{t("details.noAccessTerm")}</span>
                </label>
                if (!noAccessTerm) {
                  <label class="block space-y-1 max-w-xs">
                    <span class="field-label">
                      {t("details.accessLifetime")}
                    </span>
                    <input
                      class="field-input"
                      type="datetime-local"
                      step="60"
                      value={accessEnd}
                      onInput={(e) => {
                        accessEnd = (e.target as HTMLInputElement).value;
                      }}
                      disabled={issuing}
                    />
                  </label>
                }
              </div>

              if (linkTooLong()) {
                <p class="text-xs text-(--color-danger)">
                  {t("details.linkOutlivesAccess")}
                </p>
              }

              <div class="flex flex-wrap gap-2">
                for (const badge of constraintBadges(); key badge) {
                  <span
                    class="px-2.5 py-1 rounded-full border border-(--color-border-strong) bg-(--color-surface-muted) text-xs font-semibold text-(--color-text-nav)"
                  >
                    {badge}
                  </span>
                }
              </div>

              <div class="flex flex-col md:flex-row gap-3 md:items-end">
                <button
                  class="action-secondary md:w-auto"
                  onClick={generateTicket}
                  disabled={issuing || linkTooLong()}
                >
                  {issuing
                    ? t("details.creatingLink")
                    : t("details.createLinkButton")}
                </button>
                <textarea
                  class="block w-full min-h-24 px-3 py-2 border border-(--color-border-input) rounded-lg leading-5 bg-(--color-surface-muted) text-(--color-text-muted) placeholder-(--color-text-secondary) focus:outline-none focus:border-(--color-accent-focus) focus:ring-1 focus:ring-(--color-accent-ring) text-xs font-mono"
                  readonly
                  value={ticket}
                  placeholder={t("details.linkPlaceholder")}
                />
              </div>
            </div>
          </div>

          <div>
            <div class="mb-3">
              <div class="text-(--color-text-secondary) mb-1 font-semibold">
                {t("details.invites")}
              </div>
            </div>
            <div
              class="bg-(--color-modal-inset) border border-(--color-modal-divider) rounded-xl p-4"
            >
              if (invites.length === 0) {
                <p class="text-sm text-(--color-text-muted)">
                  {t("details.noInvites")}
                </p>
              } else {
                <ul class="space-y-2">
                  for (const invite of invites; key invite.entitlementId) {
                    <li
                      class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2 border-b border-(--color-modal-divider) last:border-0 pb-2 last:pb-0"
                    >
                      <div class="min-w-0">
                        <p
                          class="flex items-center gap-2 text-sm font-medium text-(--color-text-heading)"
                        >
                          <span
                            class={`shrink-0 px-2 py-0.5 rounded text-[10px] font-bold border ${inviteStatusClass(
                              invite.status,
                            )}`}
                          >
                            {t(inviteStatusKey(invite.status))}
                          </span>
                          <span class="text-xs text-(--color-text-muted)">
                            {tf("details.inviteCreated", {
                              date: new Date(invite.createdAt).toLocaleString(),
                            })}
                          </span>
                        </p>
                        <p class="text-xs text-(--color-text-muted) mt-1">
                          {inviteDetailLine(invite)}
                        </p>
                      </div>
                      if (revokeActionKey(invite.status, invite.bound)) {
                        <button
                          class="action-danger disabled:opacity-50"
                          onClick={() => revokeInvite(invite.entitlementId)}
                          disabled={revokingInviteId === invite.entitlementId}
                        >
                          {revokeActionLabel(invite)}
                        </button>
                      }
                    </li>
                  }
                </ul>
              }
            </div>
          </div>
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
