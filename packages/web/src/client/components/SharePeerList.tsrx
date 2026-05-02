import type { SharePeer } from "../api-contracts.mts";
import { formatTelemetryLabel } from "../utils/telemetry.mts";

export component SharePeerList(&{
  peers,
  onRevoke,
  onCapabilityChange,
}: {
  peers: SharePeer[];
  onRevoke: (peerId: string) => void;
  onCapabilityChange?: (peerId: string, capability: "Read" | "Write") => void;
}) {
  <div>
    <div class="text-zinc-400 mb-3 font-semibold">"Connected peers"</div>
    <div class="bg-black/40 border border-white/5 rounded-xl p-4 space-y-2">
      if (peers.length === 0) {
        <p class="text-sm text-zinc-500">"No peers observed for this share."</p>
      } else {
        for (const peer of peers; key peer.peerId) {
          <div
            class="flex items-center justify-between gap-3 border border-white/10 rounded-lg p-3"
          >
            <div class="min-w-0">
              <p class="text-xs font-mono text-zinc-300 truncate">
                {peer.peerId}
              </p>
              <p class="text-xs text-zinc-500">
                {`${peer.capability} · ${formatTelemetryLabel(
                  peer.connectionPath,
                )} · ${formatTelemetryLabel(
                  peer.transferDirection,
                )} · ${formatTelemetryLabel(peer.syncState)}`}
              </p>
            </div>
            <div class="flex items-center gap-2">
              if (onCapabilityChange) {
                <select
                  class="px-2 py-1.5 rounded-lg border border-white/10 bg-black/40 text-zinc-200 text-xs"
                  value={peer.capability}
                  onChange={(e: Event) => {
                    const next = (e.target as HTMLSelectElement).value as "Read" | "Write";
                    onCapabilityChange(peer.peerId, next);
                  }}
                >
                  <option value="Read">"Read"</option>
                  <option value="Write">"Write"</option>
                </select>
              }
              <button
                class="inline-flex items-center justify-center gap-2 px-3 py-1.5 rounded-lg border border-red-500/20 bg-red-500/10 text-red-200 hover:bg-red-500/20 text-xs font-semibold transition"
                onClick={() => onRevoke(peer.peerId)}
              >"Revoke"</button>
            </div>
          </div>
        }
      }
    </div>
  </div>
}
