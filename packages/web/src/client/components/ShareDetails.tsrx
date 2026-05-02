import { track, effect } from "ripple";
import { apiDataClient } from "../api-data.mts";
import type { SyncProgress } from "../api-contracts.mts";
import type { SharePeer } from "../api-contracts.mts";
import type { Share, ShareCapability } from "../api-contracts.mts";
import { startPolling } from "../utils/polling.mts";
import { ShareSyncStatus } from "./ShareSyncStatus.tsrx";
import { SharePeerList } from "./SharePeerList.tsrx";

const TERMINAL_PHASES = new Set(["completed", "error"]);

export component ShareDetails(&{
  shareId,
  onClose,
  onShareRemoved,
}: {
  shareId: string;
  onClose: () => void;
  onShareRemoved?: () => void;
}) {
  let &[share] = track<Share | null>(null);
  let &[loading] = track(true);
  let &[error] = track<string | null>(null);
  let &[ticket] = track<string>("");
  let &[copiedTicket] = track(false);
  let &[syncProgress] = track<SyncProgress | null>(null);
  let &[peers] = track<SharePeer[]>([]);
  let peerLoadSeq = 0;
  let &[showRemoveConfirm] = track(false);
  let &[removing] = track(false);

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
      // Ignore; endpoint returns null / 404 when no sync has run yet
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

  async function generateTicket(mode: ShareCapability) {
    try {
      const res = await apiDataClient.issueShareTicket(
        { docId: shareId, mode },
      );
      const entId = res.entitlements[0]?.entitlementId;
      ticket = entId ? `${res.ticket}#${entId}` : res.ticket;
    } catch (e) {
      error = (e as Error).message;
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
      // Notify parent to refresh the share list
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
    pollSyncProgress();

    return startPolling(() => {
      refreshShareSilent();
      loadPeers();
      const p = syncProgress;
      if (!p || !TERMINAL_PHASES.has(p.phase)) {
        pollSyncProgress();
      }
    }, 2000);
  });

  <div
    class="fixed inset-0 bg-[var(--color-overlay)] backdrop-blur-sm z-50 flex items-center justify-center p-4"
    onClick={onClose}
  >
    <div
      class="bg-[var(--color-modal-bg)] border border-[var(--color-modal-border)] rounded-2xl max-w-4xl w-full max-h-[90vh] overflow-hidden shadow-[var(--shadow-modal)]"
      onClick={(e) => e.stopPropagation()}
    >
      <div
        class="flex items-center justify-between p-6 border-b border-[var(--color-modal-divider)]"
      >
        <h2 class="text-xl font-bold text-[var(--color-text-heading)]">
          {share?.name || "Share details"}
        </h2>
        <button
          class="text-[var(--color-text-secondary)] hover:text-[var(--color-text-primary)] transition p-2 hover:bg-[var(--color-surface-hover)] rounded"
          onClick={onClose}
        >"✕"</button>
      </div>

      <div class="p-6 overflow-y-auto max-h-[calc(90vh-180px)]">
        if (loading) {
          <div
            class="text-center py-12 text-[var(--color-text-muted)]"
          >"Loading..."</div>
        } else if (error) {
          <div
            class="bg-[var(--color-danger-bg)] border border-[var(--color-danger-border)] text-[var(--color-danger)] p-4 rounded-xl"
          >
            <span class="text-xl">"⚠️"</span>
            <span>{error}</span>
          </div>
        } else {
          <div class="space-y-6">
            <div class="grid grid-cols-2 gap-4 text-sm">
              <div>
                <div
                  class="text-[var(--color-text-secondary)] mb-1"
                >"Share ID"</div>
                <div
                  class="font-mono text-xs text-[var(--color-text-muted)] break-all"
                >
                  {share?.id || shareId}
                </div>
              </div>
              <div>
                <div
                  class="text-[var(--color-text-secondary)] mb-1"
                >"Capability"</div>
                <div
                  class={`font-bold ${
                    share?.capability === "Write"
                      ? "text-[var(--color-success)]"
                      : "text-[var(--color-text-muted)]"
                  }`}
                >
                  {share?.capability || "Read"}
                </div>
              </div>
              if (share?.rootPath) {
                <div class="col-span-2">
                  <div
                    class="text-[var(--color-text-secondary)] mb-1"
                  >"Local directory"</div>
                  <div class="font-mono text-xs text-[var(--color-text-muted)]">
                    {share.rootPath}
                  </div>
                </div>
              }
            </div>

            <ShareSyncStatus progress={syncProgress} />

            <SharePeerList
              {peers}
              onRevoke={revokePeer}
              onCapabilityChange={changePeerCapability}
            />

            <div>
              <div
                class="text-[var(--color-text-secondary)] mb-3 font-semibold"
              >"Tickets"</div>
              <div
                class="bg-[var(--color-modal-inset)] border border-[var(--color-modal-divider)] rounded-xl p-4 space-y-3"
              >
                <div class="flex gap-2">
                  <button
                    class="inline-flex items-center justify-center gap-2 px-4 py-2 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface-muted)] text-[var(--color-text-muted)] hover:bg-[var(--color-surface-hover)] hover:text-[var(--color-text-primary)] text-xs font-bold tracking-wide transition-all"
                    onClick={() => generateTicket("Read")}
                  >"Generate Read Ticket"</button>
                  if (share?.capability === "Write") {
                    <button
                      class="inline-flex items-center justify-center gap-2 px-4 py-2 rounded-lg bg-[var(--color-info)] hover:opacity-90 text-white text-xs font-bold tracking-wide shadow-lg transition-all"
                      onClick={() => generateTicket("Write")}
                    >"Generate Write Ticket"</button>
                  }
                </div>

                <textarea
                  class="block w-full min-h-24 px-3 py-2 border border-[var(--color-border-input)] rounded-lg leading-5 bg-[var(--color-surface-muted)] text-[var(--color-text-muted)] placeholder-[var(--color-text-secondary)] focus:outline-none focus:border-[var(--color-accent-focus)] focus:ring-1 focus:ring-[var(--color-accent-ring)] text-xs font-mono"
                  readonly
                  value={ticket}
                  placeholder="Ticket will appear here..."
                />
              </div>
            </div>
          </div>
        }
      </div>

      <div
        class="p-6 border-t border-[var(--color-modal-divider)] flex gap-3 justify-between"
      >
        <button
          class={`px-4 py-2 rounded-lg text-sm font-bold border transition ${
            copiedTicket
              ? "border-[var(--color-success-border)] bg-[var(--color-success-bg)] text-[var(--color-success)]"
              : "border-[var(--color-border)] bg-[var(--color-surface-muted)] text-[var(--color-text-muted)] hover:bg-[var(--color-surface-hover)]"
          }`}
          onClick={copyTicket}
        >
          {copiedTicket ? "✓ Copied" : "📋 Copy Ticket"}
        </button>
        <button
          class="px-4 py-2 rounded-lg text-sm font-bold border border-[var(--color-danger-border)] bg-[var(--color-danger-bg)] text-[var(--color-danger)] hover:opacity-90 transition"
          onClick={() => {
            showRemoveConfirm = true;
          }}
        >"🗑️ Remove Share"</button>
      </div>

      if (showRemoveConfirm) {
        <div
          class="fixed inset-0 bg-[var(--color-overlay)] backdrop-blur-sm z-50 flex items-center justify-center p-4"
          onClick={() => {
            showRemoveConfirm = false;
          }}
        >
          <div
            class="bg-[var(--color-modal-bg)] border border-[var(--color-modal-border)] rounded-2xl max-w-md w-full shadow-[var(--shadow-modal)]"
            onClick={(e) => e.stopPropagation()}
          >
            <div class="p-6">
              <h3
                class="text-lg font-bold text-[var(--color-text-heading)] mb-2"
              >"Remove Share?"</h3>
              <p
                class="text-[var(--color-text-muted)] text-sm mb-4"
              >"This will reject all pending tickets for this share. Files on disk will not be deleted."</p>
              <div
                class="bg-[var(--color-warning-bg)] border border-[var(--color-warning-border)] rounded-lg p-3 mb-4"
              >
                <p
                  class="text-xs text-[var(--color-warning)]"
                >"⚠️ This action cannot be undone."</p>
              </div>
            </div>
            <div
              class="p-6 border-t border-[var(--color-modal-divider)] flex gap-3 justify-end"
            >
              <button
                class="px-4 py-2 rounded-lg text-sm font-bold border border-[var(--color-border)] bg-[var(--color-surface-muted)] text-[var(--color-text-muted)] hover:bg-[var(--color-surface-hover)] transition"
                onClick={() => {
                  showRemoveConfirm = false;
                }}
                disabled={removing}
              >"Cancel"</button>
              <button
                class="px-4 py-2 rounded-lg text-sm font-bold border border-[var(--color-danger-border)] bg-[var(--color-danger-bg)] text-[var(--color-danger)] hover:opacity-90 transition disabled:opacity-50"
                onClick={handleRemoveConfirm}
                disabled={removing}
              >
                {removing ? "⏳ Removing..." : "🗑️ Remove"}
              </button>
            </div>
          </div>
        </div>
      }
    </div>
  </div>
}
