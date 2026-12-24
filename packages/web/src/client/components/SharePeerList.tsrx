import type { SharePeer } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
import { shortPeerId } from "../utils/formatters.mts";
import { read, type Reactive } from "../utils/reactive.mts";
import { track } from "ripple";
import {
  SpaceTrustControls,
  type SpaceTrustValues,
} from "./SpaceTrustControls.tsrx";
import { RevokeScopeNote } from "./RevokeScopeNote.tsrx";

const AVATAR_CLASSES = [
  "bg-(--color-accent) text-white",
  "bg-(--color-success-bg) text-(--color-success)",
  "bg-(--color-info-bg) text-(--color-info)",
  "bg-(--color-warning-bg) text-(--color-warning)",
];

function peerHash(peerId: string): number {
  let hash = 0;
  for (const char of peerId) {
    hash = (hash * 31 + char.charCodeAt(0)) % 997;
  }
  return hash;
}

function peerInitials(peerId: string): string {
  return (
    peerId
      .replace(/[^a-zA-Z0-9]/g, "")
      .slice(0, 2)
      .toUpperCase() || "P"
  );
}

/** The name the operator gave the device, or its short id when unnamed. */
function peerTitle(peer: SharePeer): string {
  return peer.displayName ?? `${t("peers.person")} ${shortPeerId(peer.peerId)}`;
}

function connectionLabel(value: string): string {
  switch (value) {
    case "direct":
      return t("conn.direct");
    case "relay":
      return t("conn.relay");
    default:
      return t("conn.pending");
  }
}

function directionLabel(value: string): string {
  switch (value) {
    case "upload":
      return t("dir.upload");
    case "download":
      return t("dir.download");
    case "bidirectional":
      return t("dir.bidirectional");
    default:
      return t("dir.idle");
  }
}

function syncLabel(value: string): string {
  switch (value) {
    case "syncing":
      return t("sync.syncing");
    case "completed":
      return t("sync.upToDate");
    case "error":
      return t("sync.needsAttention");
    default:
      return t("sync.ready");
  }
}

export function SharePeerList({
  peers,
  onRevoke,
  onCapabilityChange,
  trustCapsByPeer,
  onTrustChange,
  trustBusyPeerId,
}: {
  peers: Reactive<SharePeer[]>;
  /** Omitted by read-only hosts (the network view), which render no revoke control. */
  onRevoke?: (peerId: string) => void;
  onCapabilityChange?: (peerId: string, capability: "Read" | "Write") => void;
  /** Outgoing trust caps that *we* have granted each peer for this space. */
  trustCapsByPeer?: Reactive<Record<string, SpaceTrustValues>>;
  /** Persist a per-peer trust grant change for this space. */
  onTrustChange?: (peerId: string, next: SpaceTrustValues) => void;
  /** Peer with an in-flight trust mutation; controls disabled while equal. */
  trustBusyPeerId?: Reactive<string | null>;
}) @{
  <div>
    <div>
      <div class="text-(--color-text-secondary) mb-1 font-semibold">
        {t("nav.people")}
      </div>
      <p class="text-xs text-(--color-text-muted) mb-3">{t("peers.manage")}</p>
    </div>
    <div class="bg-(--color-modal-inset) border border-(--color-modal-divider) rounded-xl p-4 space-y-2">
      @if (read(peers).length === 0) {
        <div class="empty-state space-y-2">
          <p class="text-base font-semibold text-(--color-text-heading)">
            {t("peers.emptyTitle")}
          </p>
          <p class="text-sm text-(--color-text-secondary)">
            {t("peers.emptyBody")}
          </p>
        </div>
      } @else {
        @for (const peer of read(peers); key peer.peerId) {
          <div class="flex flex-col md:flex-row md:items-center justify-between gap-3 border border-(--color-border) rounded-lg p-3 bg-(--color-row-bg)">
            <div class="flex items-center gap-3 min-w-0">
              <div
                class={`w-10 h-10 rounded-full flex items-center justify-center text-xs font-bold border border-(--color-border) shrink-0 ${
                  AVATAR_CLASSES[peerHash(peer.peerId) % AVATAR_CLASSES.length]
                }`}
              >
                {peerInitials(peer.peerId)}
              </div>
              <div class="min-w-0">
                <p class="text-sm font-semibold text-(--color-text-heading) truncate">
                  {peerTitle(peer)}
                </p>
                <p class="text-xs text-(--color-text-secondary)">
                  {`${
                    peer.capability === "Write"
                      ? t("access.edit")
                      : t("access.view")
                  } · ${syncLabel(peer.syncState)}`}
                </p>
                <p class="text-xs text-(--color-text-muted)">
                  {`${connectionLabel(peer.connectionPath)} · ${directionLabel(
                    peer.transferDirection,
                  )}`}
                </p>
                @if (onTrustChange) {
                  <SpaceTrustControls
                    caps={track(
                      () =>
                        read(trustCapsByPeer)?.[peer.peerId] ?? {
                          canDiscover: false,
                          canSyncFrom: false,
                        },
                    )}
                    disabled={track(
                      () => read(trustBusyPeerId) === peer.peerId,
                    )}
                    onUpdate={(next) => onTrustChange?.(peer.peerId, next)}
                  />
                }
              </div>
            </div>
            <div class="flex items-center gap-2 md:shrink-0">
              @if (onCapabilityChange) {
                <select
                  class="px-2 py-1.5 rounded-lg border border-(--color-border-input) bg-(--color-surface-muted) text-(--color-text-primary) text-xs"
                  value={peer.capability}
                  onInput={(e: Event) => {
                    const next = (e.target as HTMLSelectElement).value as
                      "Read" | "Write";
                    onCapabilityChange(peer.peerId, next);
                  }}
                >
                  <option value="Read">{t("access.view")}</option>
                  <option value="Write">{t("access.edit")}</option>
                </select>
              }
              @if (onRevoke) {
                <button
                  class="inline-flex items-center justify-center gap-2 px-3 py-1.5 rounded-lg border border-(--color-danger-border) bg-(--color-danger-bg) text-(--color-danger) hover:opacity-90 text-xs font-semibold transition"
                  onClick={() => onRevoke(peer.peerId)}
                >
                  {t("people.revoke")}
                </button>
              }
            </div>
          </div>
        }
      }
    </div>
    @if (onRevoke) {
      <RevokeScopeNote />
    }
  </div>
}
