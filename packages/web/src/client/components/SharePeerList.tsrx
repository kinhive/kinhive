import type { SharePeer } from "../api-contracts.mts";
import {
  SpaceTrustControls,
  type SpaceTrustValues,
} from "./SpaceTrustControls.tsrx";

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
  return peerId.replace(/[^a-zA-Z0-9]/g, "").slice(0, 2).toUpperCase() || "P";
}

function shortPeerId(peerId: string): string {
  return peerId.length > 18
    ? `${peerId.slice(0, 10)}...${peerId.slice(-4)}`
    : peerId;
}

function connectionLabel(value: string): string {
  switch (value) {
    case "direct":
      return "Direct connection";
    case "relay":
      return "Relay connection";
    default:
      return "Connection pending";
  }
}

function directionLabel(value: string): string {
  switch (value) {
    case "upload":
      return "Sending changes";
    case "download":
      return "Receiving changes";
    case "bidirectional":
      return "Two-way sync";
    default:
      return "Idle";
  }
}

function syncLabel(value: string): string {
  switch (value) {
    case "syncing":
      return "Syncing";
    case "completed":
      return "Up to date";
    case "error":
      return "Needs attention";
    default:
      return "Ready";
  }
}

export component SharePeerList(&{
  peers,
  onRevoke,
  onCapabilityChange,
  trustCapsByPeer,
  onTrustChange,
  trustBusyPeerId,
}: {
  peers: SharePeer[];
  onRevoke: (peerId: string) => void;
  onCapabilityChange?: (peerId: string, capability: "Read" | "Write") => void;
  /** Outgoing trust caps that *we* have granted each peer for this space. */
  trustCapsByPeer?: Record<string, SpaceTrustValues>;
  /** Persist a per-peer trust grant change for this space. */
  onTrustChange?: (peerId: string, next: SpaceTrustValues) => void;
  /** Peer with an in-flight trust mutation; controls disabled while equal. */
  trustBusyPeerId?: string | null;
}) {
  <div>
    <div>
      <div class="text-(--color-text-secondary) mb-1 font-semibold">
        "People with access"
      </div>
      <p class="text-xs text-(--color-text-muted) mb-3">
        "Manage devices and people that can open this folder."
      </p>
    </div>
    <div
      class="bg-(--color-modal-inset) border border-(--color-modal-divider) rounded-xl p-4 space-y-2"
    >
      if (peers.length === 0) {
        <div class="empty-state space-y-2">
          <p class="text-base font-semibold text-(--color-text-heading)">
            "Only you have access"
          </p>
          <p class="text-sm text-(--color-text-secondary)">
            "Create a link below and share it with someone you trust. Joined
            people will appear here with their access level."
          </p>
        </div>
      } else {
        for (const peer of peers; key peer.peerId) {
          <div
            class="flex flex-col md:flex-row md:items-center justify-between gap-3 border border-(--color-border) rounded-lg p-3 bg-(--color-row-bg)"
          >
            <div class="flex items-center gap-3 min-w-0">
              <div
                class={`w-10 h-10 rounded-full flex items-center justify-center text-xs font-bold border border-(--color-border) shrink-0 ${AVATAR_CLASSES[peerHash(
                  peer.peerId,
                ) %
                  AVATAR_CLASSES.length]}`}
              >
                {peerInitials(peer.peerId)}
              </div>
              <div class="min-w-0">
                <p
                  class="text-sm font-semibold text-(--color-text-heading) truncate"
                >
                  {`Person ${shortPeerId(peer.peerId)}`}
                </p>
                <p class="text-xs text-(--color-text-secondary)">
                  {`${
                    peer.capability === "Write" ? "Can edit" : "Can view"
                  } · ${syncLabel(peer.syncState)}`}
                </p>
                <p class="text-xs text-(--color-text-muted)">
                  {`${connectionLabel(peer.connectionPath)} · ${directionLabel(
                    peer.transferDirection,
                  )}`}
                </p>
                if (onTrustChange) {
                  <SpaceTrustControls
                    caps={trustCapsByPeer?.[peer.peerId] ??
                      {
                        canDiscover: false,
                        canSyncFrom: false,
                        canAnnounceTo: false,
                      }}
                    disabled={trustBusyPeerId === peer.peerId}
                    onUpdate={(next) => onTrustChange(peer.peerId, next)}
                  />
                }
              </div>
            </div>
            <div class="flex items-center gap-2 md:shrink-0">
              if (onCapabilityChange) {
                <select
                  class="px-2 py-1.5 rounded-lg border border-(--color-border-input) bg-(--color-surface-muted) text-(--color-text-primary) text-xs"
                  value={peer.capability}
                  onInput={(e: Event) => {
                    const next = (e.target as HTMLSelectElement).value as "Read" | "Write";
                    onCapabilityChange(peer.peerId, next);
                  }}
                >
                  <option value="Read">"View"</option>
                  <option value="Write">"Edit"</option>
                </select>
              }
              <button
                class="inline-flex items-center justify-center gap-2 px-3 py-1.5 rounded-lg border border-(--color-danger-border) bg-(--color-danger-bg) text-(--color-danger) hover:opacity-90 text-xs font-semibold transition"
                onClick={() => onRevoke(peer.peerId)}
              >
                "Remove"
              </button>
            </div>
          </div>
        }
      }
    </div>
  </div>
}
