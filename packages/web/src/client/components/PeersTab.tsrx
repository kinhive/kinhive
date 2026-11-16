import { track } from "ripple";
import type { PeerSession, PeerTrustSummary } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
import { shortPeerId } from "../utils/formatters.mts";
import { formatTelemetryLabel } from "../utils/telemetry.mts";
import { RevokeScopeNote } from "./RevokeScopeNote.tsrx";

/** The name the operator gave the device, or its short id when unnamed. */
function peerTitle(peer: PeerSession): string {
  return peer.displayName ?? shortPeerId(peer.peerId);
}

/** One access group: the Spaces one bundle created, or one edge granted on its own. */
type AccessGroup = {
  key: string;
  bundleId: string | null;
  spaceIds: string[];
};

function accessGroups(
  trustPeers: PeerTrustSummary[],
  peerId: string,
): AccessGroup[] {
  const summary = trustPeers.find((entry) => entry.granteeNodeId === peerId);
  if (!summary) return [];
  const byBundle = new Map<string, string[]>();
  for (const edge of summary.grants) {
    const bundle = edge.bundleId ?? "";
    const spaces = byBundle.get(bundle) ?? [];
    spaces.push(edge.spaceId);
    byBundle.set(bundle, spaces);
  }
  const groups: AccessGroup[] = [];
  for (const [bundle, spaceIds] of byBundle) {
    groups.push({
      key: bundle === "" ? spaceIds.join(",") : bundle,
      bundleId: bundle === "" ? null : bundle,
      spaceIds,
    });
  }
  return groups;
}

function includesNewSpaces(
  trustPeers: PeerTrustSummary[],
  peerId: string,
): boolean {
  const summary = trustPeers.find((entry) => entry.granteeNodeId === peerId);
  return summary?.includeInNewSpaces ?? false;
}

/** A creation-time bundle names the Space it was created with; any other id is opaque. */
function bundleName(bundleId: string): string {
  return bundleId.startsWith("new-space:")
    ? t("peers.creationDefault")
    : `${t("peers.bundle")} ${bundleId.slice(0, 8)}`;
}

/** The Space's display name when the listing knows one, else its short id. */
function spaceLabel(
  shareNames: Record<string, string>,
  spaceId: string,
): string {
  const name = shareNames[spaceId];
  return name && name.length > 0 ? name : spaceId.slice(0, 8);
}

export component PeersTab(&{
  peers,
  peersLoading,
  peersError,
  trustPeers,
  shareNames,
  onRevokePeer,
  onRenamePeer,
  onSetNewSpaceDefault,
  onRevokeBundle,
}: {
  peers: PeerSession[];
  peersLoading: boolean;
  peersError: string | null;
  /** Per-peer trust view: the Spaces granted, their bundles and the creation default. */
  trustPeers: PeerTrustSummary[];
  /** Space id → display name, so a granted Space reads as the folder the operator knows. */
  shareNames: Record<string, string>;
  onRevokePeer: (peerId: string) => void;
  /** Store the name for a device; `null` clears it. */
  onRenamePeer: (peerId: string, label: string | null) => Promise<void>;
  onSetNewSpaceDefault: (peerId: string, include: boolean) => Promise<void>;
  /** Remove every edge one bundle created. */
  onRevokeBundle: (peerId: string, bundleId: string) => Promise<void>;
}) {
  let &[editingPeerId] = track<string | null>(null);
  let &[draftName] = track("");
  let &[renameError] = track<string | null>(null);
  let &[saving] = track(false);
  let &[trustBusyPeerId] = track<string | null>(null);
  let &[trustError] = track<string | null>(null);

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

  async function toggleNewSpaces(peerId: string, include: boolean) {
    trustBusyPeerId = peerId;
    trustError = null;
    try {
      await onSetNewSpaceDefault(peerId, include);
    } catch (e) {
      trustError = (e as Error).message;
    } finally {
      trustBusyPeerId = null;
    }
  }

  async function revokeBundle(peerId: string, bundleId: string) {
    trustBusyPeerId = peerId;
    trustError = null;
    try {
      await onRevokeBundle(peerId, bundleId);
    } catch (e) {
      trustError = (e as Error).message;
    } finally {
      trustBusyPeerId = null;
    }
  }

  <div class="panel p-5 space-y-3">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      {t("nav.people")}
    </h2>
    if (trustError !== null) {
      <p class="text-sm text-rose-700">{trustError}</p>
    }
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
              <div class="mt-1.5 space-y-1" data-testid="peer-trust">
                if (accessGroups(trustPeers, peer.peerId).length > 0) {
                  <div class="space-y-0.5">
                    <p class="text-xs text-(--color-text-muted)">
                      {t("peers.trustSpaces")}
                    </p>
                    for (const group of accessGroups(
                      trustPeers,
                      peer.peerId,
                    ); key group.key) {
                      <div
                        class="flex flex-wrap items-center gap-2 text-xs text-(--color-text-secondary)"
                      >
                        <span
                          class="mono-truncate"
                          title={group.spaceIds.join(", ")}
                        >
                          {`${group.spaceIds.map(
                            (spaceId) => spaceLabel(shareNames, spaceId),
                          ).join(", ")} · ${
                            group.bundleId === null
                              ? t("peers.singleGrant")
                              : bundleName(group.bundleId)
                          }`}
                        </span>
                        if (group.bundleId !== null) {
                          <button
                            type="button"
                            class="action-secondary"
                            disabled={trustBusyPeerId === peer.peerId}
                            onClick={() => {
                              void revokeBundle(
                                peer.peerId,
                                group.bundleId ?? "",
                              );
                            }}
                          >
                            {t("peers.revokeBundle")}
                          </button>
                        }
                      </div>
                    }
                  </div>
                }
                <label
                  class="inline-flex items-center gap-1.5 text-xs text-(--color-text-secondary) cursor-pointer"
                >
                  <input
                    type="checkbox"
                    class="accent-(--color-accent)"
                    checked={includesNewSpaces(trustPeers, peer.peerId)}
                    disabled={trustBusyPeerId === peer.peerId}
                    onInput={(e) => {
                      void toggleNewSpaces(
                        peer.peerId,
                        (e.target as HTMLInputElement).checked,
                      );
                    }}
                  />
                  <span>{t("peers.includeInNewSpaces")}</span>
                </label>
              </div>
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
      <RevokeScopeNote />
    }
  </div>
}
