import { track } from "ripple";
import type { PeerSession } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
import { shortPeerId } from "../utils/formatters.mts";
import { formatTelemetryLabel } from "../utils/telemetry.mts";

/** The name the operator gave the device, or its short id when unnamed. */
function peerTitle(peer: PeerSession): string {
  return peer.displayName ?? shortPeerId(peer.peerId);
}

export component PeersTab(&{
  peers,
  peersLoading,
  peersError,
  onRevokePeer,
  onRenamePeer,
}: {
  peers: PeerSession[];
  peersLoading: boolean;
  peersError: string | null;
  onRevokePeer: (peerId: string) => void;
  /** Store the name for a device; `null` clears it. */
  onRenamePeer: (peerId: string, label: string | null) => Promise<void>;
}) {
  let &[editingPeerId] = track<string | null>(null);
  let &[draftName] = track("");
  let &[renameError] = track<string | null>(null);
  let &[saving] = track(false);

  function startRename(peer: PeerSession) {
    editingPeerId = peer.peerId;
    draftName = peer.displayName ?? "";
    renameError = null;
  }

  function cancelRename() {
    editingPeerId = null;
    draftName = "";
    renameError = null;
  }

  function handleNameKeyDown(e: KeyboardEvent, peerId: string) {
    if (e.key === "Enter") {
      e.preventDefault();
      void saveRename(peerId);
    } else if (e.key === "Escape") {
      cancelRename();
    }
  }

  async function saveRename(peerId: string) {
    const trimmed = draftName.trim();
    if (!trimmed) {
      renameError = t("peers.nameRequired");
      return;
    }
    if (trimmed.length > 64) {
      renameError = t("peers.nameTooLong");
      return;
    }
    saving = true;
    renameError = null;
    try {
      await onRenamePeer(peerId, trimmed);
      editingPeerId = null;
      draftName = "";
    } catch (e) {
      renameError = (e as Error).message;
    } finally {
      saving = false;
    }
  }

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
              if (editingPeerId === peer.peerId) {
                <div class="space-y-1">
                  <label class="space-y-1 block">
                    <span class="field-label">{t("peers.nameLabel")}</span>
                    <input
                      type="text"
                      class="field-input"
                      value={draftName}
                      maxlength="64"
                      disabled={saving}
                      onInput={(e) => {
                        draftName = (e.target as HTMLInputElement).value;
                      }}
                      onKeyDown={(e: KeyboardEvent) => {
                        handleNameKeyDown(e, peer.peerId);
                      }}
                    />
                  </label>
                  if (renameError !== null) {
                    <p class="text-xs text-rose-700">{renameError}</p>
                  }
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      class="action-primary disabled:opacity-50"
                      disabled={saving}
                      onClick={() => {
                        void saveRename(peer.peerId);
                      }}
                    >
                      {t("peers.nameSave")}
                    </button>
                    <button
                      type="button"
                      class="action-secondary"
                      disabled={saving}
                      onClick={cancelRename}
                    >
                      {t("action.cancel")}
                    </button>
                  </div>
                </div>
              } else {
                <p
                  class="text-sm font-semibold text-(--color-text-heading) mono-truncate"
                >
                  {peerTitle(peer)}
                </p>
              }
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
              if (editingPeerId !== peer.peerId) {
                <button
                  type="button"
                  class="action-secondary"
                  onClick={() => startRename(peer)}
                >
                  {t("peers.nameEdit")}
                </button>
              }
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
