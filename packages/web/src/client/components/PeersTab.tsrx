import type { PeerSession } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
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
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      {t("nav.people")}
    </h2>
    if (peersLoading) {
      <p class="text-sm text-(--color-text-muted)">{t("app.loading")}</p>
    } else if (peersError) {
      <p class="text-sm text-rose-700">{peersError}</p>
    } else if (peers.length === 0) {
      <p class="text-sm text-(--color-text-muted)">{t("peers.empty")}</p>
    } else {
      <div class="space-y-2">
        for (const peer of peers; key peer.peerId) {
          <div class="action-row">
            <div class="min-w-0">
              <p
                class="text-sm font-semibold text-(--color-text-heading) font-mono mono-truncate"
              >
                {peer.peerId}
              </p>
              <p class="text-xs text-(--color-text-muted)">
                {`${t("peers.path")} ${formatTelemetryLabel(
                  peer.connectionPath,
                )} · ${t("peers.direction")} ${formatTelemetryLabel(
                  peer.transferDirection,
                )} · ${t("peers.syncLabel")} ${formatTelemetryLabel(
                  peer.syncState,
                )}`}
              </p>
            </div>
            <div class="flex items-center gap-3 shrink-0">
              <span class="text-xs text-(--color-text-muted)">
                {`${peer.shareCount} ${t("peers.shareCount")}`}
              </span>
              <button
                class="action-danger"
                onClick={() => {
                  onRevokePeer(peer.peerId);
                }}
              >
                {t("people.revoke")}
              </button>
            </div>
          </div>
        }
      </div>
    }
  </div>
}
