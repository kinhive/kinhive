import { track, effect } from "ripple";
import { apiDataClient } from "../api-data.mts";
import type {
  ConflictResolveInput,
  MountInfo,
  OutgoingTrustGrant,
  Share,
  SharePeer,
  SyncConflictRecord,
  SyncProgress,
  TicketConstraint,
} from "../api-contracts.mts";
import { startPolling } from "../utils/polling.mts";
import { ShareSyncStatus } from "./ShareSyncStatus.tsrx";
import { SharePeerList } from "./SharePeerList.tsrx";
import type { SpaceTrustValues } from "./SpaceTrustControls.tsrx";

const TERMINAL_PHASES = new Set(["completed", "error"]);

type ReuseMode = "single" | "reusable" | "limited";

function toDateTimeLocalValue(date: Date): string {
  const offsetMs = date.getTimezoneOffset() * 60000;
  return new Date(date.getTime() - offsetMs).toISOString().slice(0, 16);
}

function defaultExpiryValue(): string {
  return toDateTimeLocalValue(new Date(Date.now() + 60 * 60 * 1000));
}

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
  let &[syncProgress] = track<SyncProgress | null>(null);
  let &[peers] = track<SharePeer[]>([]);
  let &[conflicts] = track<SyncConflictRecord[]>([]);
  let &[reuseMode] = track<ReuseMode>("single");
  let &[maxUses] = track(5);
  let &[useExpiry] = track(true);
  let &[expiresAt] = track(defaultExpiryValue());
  let &[issuing] = track(false);
  let peerLoadSeq = 0;
  let &[showRemoveConfirm] = track(false);
  let &[removing] = track(false);
  let &[trustCapsByPeer] = track<Record<string, SpaceTrustValues>>({});
  let &[trustBusyPeerId] = track<string | null>(null);

  function buildConstraints(): TicketConstraint[] {
    const constraints: TicketConstraint[] = [];

    if (reuseMode === "single") {
      constraints.push({ type: "max_uses", max: 1 });
    } else if (reuseMode === "limited") {
      constraints.push({ type: "max_uses", max: Math.max(2, maxUses) });
    }

    if (useExpiry && expiresAt) {
      const durationSecs = Math.max(
        1,
        Math.floor((new Date(expiresAt).getTime() - Date.now()) / 1000),
      );
      constraints.push({ type: "expires_after", durationSecs });
    }

    return constraints;
  }

  function constraintBadges(): string[] {
    const badges = [
      reuseMode === "single"
        ? "Single-use"
        : reuseMode === "limited"
          ? `${Math.max(2, maxUses)} uses max`
          : "Reusable",
    ];

    badges.push(
      useExpiry && expiresAt
        ? `Expires ${new Date(expiresAt).toLocaleString()}`
        : "No expiry",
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
          canAnnounceTo: grant.canAnnounceTo,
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
      const noneGranted =
        !next.canDiscover && !next.canSyncFrom && !next.canAnnounceTo;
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
          canAnnounceTo: next.canAnnounceTo,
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

  async function generateTicket() {
    if (issuing) return;
    issuing = true;
    error = null;
    try {
      const constraints = buildConstraints();
      const expiresAtValue =
        useExpiry && expiresAt ? new Date(expiresAt).toISOString() : undefined;
      const res = await apiDataClient.createInvite({
        spaceId: shareId,
        expiresAt: expiresAtValue,
        constraints,
      });
      ticket = res.invite;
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

  async function handleRemoveConfirm() {
    removing = true;
    error = null;
    try {
      await apiDataClient.removeShare({ shareId });
      showRemoveConfirm = false;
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
    }, 10000);

    return () => {
      stopFast();
      stopConflicts();
    };
  });

  <div
    class="fixed inset-0 bg-(--color-overlay) backdrop-blur-sm z-50 flex items-center justify-center p-4"
    onClick={onClose}
  >
    <div
      class="bg-(--color-modal-bg) border border-(--color-modal-border) rounded-2xl max-w-5xl w-full max-h-[90vh] overflow-hidden shadow-(--shadow-modal)"
      onClick={(e) => e.stopPropagation()}
    >
      <div
        class="flex items-start justify-between gap-4 p-6 border-b border-(--color-modal-divider) bg-(--color-modal-subtle)"
      >
        <div>
          <p
            class="text-xs uppercase tracking-[0.18em] text-(--color-text-label)"
          >
            "Folder sharing"
          </p>
          <h2 class="text-2xl font-bold text-(--color-text-heading) mt-1">
            {share?.name || "Folder details"}
          </h2>
          <p class="text-sm text-(--color-text-secondary) mt-1">
            "Invite people, tune link access, and monitor sync from one place."
          </p>
        </div>
        <button
          class="text-(--color-text-secondary) hover:text-(--color-text-primary) transition p-2 hover:bg-(--color-surface-hover) rounded"
          onClick={onClose}
        >
          "Close"
        </button>
      </div>

      <div class="p-6 overflow-y-auto max-h-[calc(90vh-188px)]">
        if (loading) {
          <div class="text-center py-12 text-(--color-text-muted)">
            "Loading folder sharing details..."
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
                <p class="field-label">"Folder ID"</p>
                <p
                  class="font-mono text-xs text-(--color-text-muted) break-all mt-2"
                >
                  {share?.id || shareId}
                </p>
              </div>
              <div
                class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4"
              >
                <p class="field-label">"Your access"</p>
                <p
                  class={`text-sm font-bold mt-2 ${
                    share?.capability === "Write"
                      ? "text-(--color-success)"
                      : "text-(--color-text-muted)"
                  }`}
                >
                  {share?.capability === "Write" ? "Can edit" : "Can view"}
                </p>
              </div>
              <div
                class="rounded-xl border border-(--color-modal-divider) bg-(--color-modal-inset) p-4"
              >
                <p class="field-label">"Local directory"</p>
                <p
                  class="font-mono text-xs text-(--color-text-muted) break-all mt-2"
                >
                  {share?.rootPath || "No local directory recorded"}
                </p>
              </div>
            </div>

            <ShareSyncStatus progress={syncProgress} />

            if (conflicts.length > 0) {
              <div>
                <div class="mb-3">
                  <div class="text-(--color-danger) mb-1 font-semibold">
                    {`${conflicts.length} sync conflict${
                      conflicts.length === 1 ? "" : "s"
                    }`}
                  </div>
                  <p class="text-xs text-(--color-text-muted)">
                    "Files that could not be synced automatically."
                  </p>
                  if (conflicts.length > 1) {
                    <div class="flex gap-2 mt-2">
                      <button
                        class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                        onClick={() => resolveAllConflicts("keep_local")}
                      >
                        "Resolve All — Keep Local"
                      </button>
                      <button
                        class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                        onClick={() => resolveAllConflicts("keep_remote")}
                      >
                        "Resolve All — Keep Remote"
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
                          click={() => resolveConflict(
                            c.relativePath,
                            c.kind,
                            "keep_local",
                          )}
                        >
                          "Keep Local"
                        </button>
                        <button
                          class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                          click={() => resolveConflict(
                            c.relativePath,
                            c.kind,
                            "keep_remote",
                          )}
                        >
                          "Keep Remote"
                        </button>
                        <button
                          class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
                          click={() => resolveConflict(
                            c.relativePath,
                            c.kind,
                            "keep_both",
                          )}
                        >
                          "Keep Both"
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
                  "Create invite link"
                </div>
                <p class="text-xs text-(--color-text-muted)">
                  "Choose what this folder link allows before sharing it."
                </p>
              </div>
              <div
                class="bg-(--color-modal-inset) border border-(--color-modal-divider) rounded-xl p-4 space-y-4"
              >
                <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
                  <label class="space-y-1">
                    <span class="field-label">"Reuse"</span>
                    <select
                      class="field-input"
                      value={reuseMode}
                      onInput={(e) => {
                        reuseMode =
                          (e.target as HTMLSelectElement).value as ReuseMode;
                      }}
                      disabled={issuing}
                    >
                      <option value="single">"Single-use"</option>
                      <option value="reusable">"Reusable"</option>
                      <option value="limited">"Limited uses"</option>
                    </select>
                  </label>
                  if (reuseMode === "limited") {
                    <label class="space-y-1">
                      <span class="field-label">"Use limit"</span>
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
                </div>

                <label
                  class="flex items-center gap-2 text-sm text-(--color-text-primary)"
                >
                  <input
                    type="checkbox"
                    checked={useExpiry}
                    onInput={(e) => {
                      useExpiry = (e.target as HTMLInputElement).checked;
                    }}
                    disabled={issuing}
                  />
                  <span>"Expire this link"</span>
                </label>
                if (useExpiry) {
                  <label class="block space-y-1 max-w-xs">
                    <span class="field-label">"Expiry"</span>
                    <input
                      class="field-input"
                      type="datetime-local"
                      step="60"
                      value={expiresAt}
                      onInput={(e) => {
                        expiresAt = (e.target as HTMLInputElement).value;
                      }}
                      disabled={issuing}
                    />
                  </label>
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
                    disabled={issuing}
                  >
                    {issuing ? "Creating link..." : "Create link"}
                  </button>
                  <textarea
                    class="block w-full min-h-24 px-3 py-2 border border-(--color-border-input) rounded-lg leading-5 bg-(--color-surface-muted) text-(--color-text-muted) placeholder-(--color-text-secondary) focus:outline-none focus:border-(--color-accent-focus) focus:ring-1 focus:ring-(--color-accent-ring) text-xs font-mono"
                    readonly
                    value={ticket}
                    placeholder="Your generated link will appear here."
                  />
                </div>
              </div>
            </div>
          </div>
        }
      </div>

      <div
        class="p-6 border-t border-(--color-modal-divider) flex flex-col md:flex-row gap-3 justify-between bg-(--color-modal-subtle)"
      >
        <button class="action-primary" onClick={copyTicket} disabled={!ticket}>
          {copiedTicket ? "Copied" : "Copy link"}
        </button>
        <button
          class="action-danger"
          onClick={() => {
            showRemoveConfirm = true;
          }}
        >
          "Remove folder"
        </button>
      </div>

      if (showRemoveConfirm) {
        <div
          class="fixed inset-0 bg-(--color-overlay) backdrop-blur-sm z-50 flex items-center justify-center p-4"
          onClick={() => {
            showRemoveConfirm = false;
          }}
        >
          <div
            class="bg-(--color-modal-bg) border border-(--color-modal-border) rounded-2xl max-w-md w-full shadow-(--shadow-modal)"
            onClick={(e) => e.stopPropagation()}
          >
            <div class="p-6">
              <h3 class="text-lg font-bold text-(--color-text-heading) mb-2">
                "Remove folder?"
              </h3>
              <p class="text-(--color-text-muted) text-sm mb-4">
                "This will disable all active links for this folder. Files on
                disk will not be deleted."
              </p>
              <div
                class="bg-(--color-warning-bg) border border-(--color-warning-border) rounded-lg p-3 mb-4"
              >
                <p class="text-xs text-(--color-warning)">
                  "This action cannot be undone."
                </p>
              </div>
            </div>
            <div
              class="p-6 border-t border-(--color-modal-divider) flex gap-3 justify-end"
            >
              <button
                class="action-secondary"
                onClick={() => {
                  showRemoveConfirm = false;
                }}
                disabled={removing}
              >
                "Cancel"
              </button>
              <button
                class="action-danger disabled:opacity-50"
                onClick={handleRemoveConfirm}
                disabled={removing}
              >
                {removing ? "Removing..." : "Remove"}
              </button>
            </div>
          </div>
        </div>
      }
    </div>
  </div>
}
