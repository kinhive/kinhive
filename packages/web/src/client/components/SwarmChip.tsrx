import type { SharePeer } from "../api-contracts.mts";
import {
  directionGlyph,
  dotGlyphs,
  pathGlyph,
  summarizeSwarm,
} from "../home/swarmSummary.mts";
import { t, tf } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";

/**
 * Compact swarm state for one folder row.
 *
 * The glyphs are decoration on top of a text label: the visible text names the
 * device count and the accessible name spells out every dimension, so colour
 * and shape are never the only signal.
 *
 * The label is built by a module-level function so the compiler wraps the call
 * in a derived and the chip re-reads its peers when they change.
 */

function directionLabel(direction: string): string {
  switch (direction) {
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

function connectionLabel(path: string): string {
  switch (path) {
    case "direct":
      return t("conn.direct");
    case "relay":
      return t("conn.relay");
    default:
      return t("conn.pending");
  }
}

function chipLabel(folderName: string, peers: SharePeer[]): string {
  const summary = summarizeSwarm(peers);
  if (summary.devices === 0) return `${folderName}: ${t("swarm.none")}`;
  return tf("swarm.label", {
    folder: folderName,
    devices: summary.devices,
    connected: summary.connected,
    direction: directionLabel(summary.direction),
    path: connectionLabel(summary.path),
  });
}

function dotRun(peers: SharePeer[]): string {
  const summary = summarizeSwarm(peers);
  const dots = dotGlyphs(summary);
  return summary.hiddenDevices > 0 ? `${dots}+${summary.hiddenDevices}` : dots;
}

function glyphRun(peers: SharePeer[]): string {
  const summary = summarizeSwarm(peers);
  return `${directionGlyph(summary.direction)}${pathGlyph(summary.path)}`;
}

export function SwarmChip({
  folderName,
  peers,
}: {
  folderName: Reactive<string>;
  peers: Reactive<SharePeer[]>;
}) @{
  <span
    class="inline-flex items-center gap-1.5 shrink-0 text-xs text-(--color-text-secondary) tabular-nums"
    role="img"
    aria-label={chipLabel(read(folderName), read(peers))}
    title={chipLabel(read(folderName), read(peers))}
    data-testid="SwarmChip"
    data-path={summarizeSwarm(read(peers)).path}
    data-direction={summarizeSwarm(read(peers)).direction}
  >
    @if (read(peers).length === 0) {
      <span aria-hidden="true">{t("swarm.none")}</span>
    } @else {
      <>
        <span aria-hidden="true" class="font-mono tracking-tight">
          {dotRun(read(peers))}
        </span>
        <span aria-hidden="true">{glyphRun(read(peers))}</span>
      </>
    }
  </span>
}
