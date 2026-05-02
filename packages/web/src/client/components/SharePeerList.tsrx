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
    <div
      class="text-[var(--color-text-secondary)] mb-3 font-semibold"
    >"Connected peers"</div>
    <div
      class="bg-[var(--color-modal-inset)] border border-[var(--color-modal-divider)] rounded-xl p-4 space-y-2"
    >
      if (peers.length === 0) {
        <p
          class="text-sm text-[var(--color-text-secondary)]"
        >"No peers observed for this share."</p>
      } else {
        for (const peer of peers; key peer.peerId) {
          <div
            class="flex items-center justify-between gap-3 border border-[var(--color-border)] rounded-lg p-3"
          >
            <div class="min-w-0">
              <p
                class="text-xs font-mono text-[var(--color-text-muted)] truncate"
              >
                {peer.peerId}
              </p>
              <p class="text-xs text-[var(--color-text-secondary)]">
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
                  class="px-2 py-1.5 rounded-lg border border-[var(--color-border-input)] bg-[var(--color-surface-muted)] text-[var(--color-text-primary)] text-xs"
                  value={peer.capability}
                  onInput={(e: Event) => {
                    const next = (e.target as HTMLSelectElement).value as "Read" | "Write";
                    onCapabilityChange(peer.peerId, next);
                  }}
                >
                  <option value="Read">"Read"</option>
                  <option value="Write">"Write"</option>
                </select>
              }
              <button
                class="inline-flex items-center justify-center gap-2 px-3 py-1.5 rounded-lg border border-[var(--color-danger-border)] bg-[var(--color-danger-bg)] text-[var(--color-danger)] hover:opacity-90 text-xs font-semibold transition"
                onClick={() => onRevoke(peer.peerId)}
              >"Revoke"</button>
            </div>
          </div>
        }
      }
    </div>
  </div>
}
