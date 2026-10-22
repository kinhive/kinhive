import type { PeerSession } from "../api-contracts.mts";
import { formatTelemetryLabel } from "../utils/telemetry.mts";

export component PeersTab(&{
  peers,
  peersLoading,
  peersError,
  onRevokePeer,
}: {
  peers: PeerSession[];
  peersLoading: boolean;
  peersError: string | null;
  onRevokePeer: (peerId: string) => void;
}) {
  <div class="panel p-5 space-y-3">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">"People"</h2>
    if (peersLoading) {
      <p class="text-sm text-(--color-text-muted)">"Loading..."</p>
    } else if (peersError) {
      <p class="text-sm text-rose-700">{peersError}</p>
    } else if (peers.length === 0) {
      <p class="text-sm text-(--color-text-muted)">"No one connected yet."</p>
    } else {
      <div class="space-y-2">
        for (const peer of peers; key peer.peerId) {
          <div class="action-row">
            <div class="min-w-0">
              <p
                class="text-sm font-semibold text-(--color-text-heading) font-mono truncate"
              >
                {peer.peerId}
              </p>
              <p class="text-xs text-(--color-text-muted)">
                {`Path: ${formatTelemetryLabel(
                  peer.connectionPath,
                )} · Direction: ${formatTelemetryLabel(
                  peer.transferDirection,
                )} · Sync: ${formatTelemetryLabel(peer.syncState)}`}
              </p>
            </div>
            <div class="flex items-center gap-3">
              <span class="text-xs text-(--color-text-muted)">
                {`${peer.shareCount} shares`}
              </span>
              <button
                class="action-danger"
                onClick={() => {
                  onRevokePeer(peer.peerId);
                }}
              >
                "Remove access"
              </button>
            </div>
          </div>
        }
      </div>
    }
  </div>
}
