import type { SharePeer } from "../api-contracts.mts";

/**
 * Compact swarm summary for one folder row.
 *
 * `SharePeerResponse` carries no "connected" flag, so the chip reads the
 * transport it does report: `connectionPath` is `unknown` when this node could
 * not determine one (neither a live connection nor remote info), and
 * `direct`/`relay` when it could. A device with a known transport is drawn
 * filled, one without is drawn hollow — authorized, transport unconfirmed.
 */

export type SwarmDirection = "upload" | "download" | "bidirectional" | "idle";
export type SwarmPath = "direct" | "relay" | "unknown";

export interface SwarmSummary {
	/** Devices with an access grant for this folder. */
	devices: number;
	/** Devices whose transport this node can see. */
	connected: number;
	direction: SwarmDirection;
	path: SwarmPath;
	/** Filled dots, capped at `MAX_DOTS`. */
	filledDots: number;
	/** Hollow dots, capped so `filledDots + hollowDots <= MAX_DOTS`. */
	hollowDots: number;
	/** Devices beyond the drawn dots. */
	hiddenDevices: number;
}

/** The chip draws at most this many dots; the rest become `+N`. */
export const MAX_DOTS = 3;

const DIRECTION_GLYPHS: Record<SwarmDirection, string> = {
	upload: "▲",
	download: "▼",
	bidirectional: "⇅",
	idle: "—",
};

const PATH_GLYPHS: Record<SwarmPath, string> = {
	direct: "⇄",
	relay: "↻",
	unknown: "?",
};

export function directionGlyph(direction: SwarmDirection): string {
	return DIRECTION_GLYPHS[direction];
}

export function pathGlyph(path: SwarmPath): string {
	return PATH_GLYPHS[path];
}

function aggregateDirection(peers: readonly SharePeer[]): SwarmDirection {
	let upload = false;
	let download = false;
	for (const peer of peers) {
		if (peer.transferDirection === "upload") upload = true;
		else if (peer.transferDirection === "download") download = true;
		else if (peer.transferDirection === "bidirectional") {
			upload = true;
			download = true;
		}
	}
	if (upload && download) return "bidirectional";
	if (upload) return "upload";
	if (download) return "download";
	return "idle";
}

/**
 * A folder is as reachable as its best path: one direct device makes the folder
 * direct, and only an all-unknown folder reports unknown.
 */
function aggregatePath(peers: readonly SharePeer[]): SwarmPath {
	let relay = false;
	let unknown = false;
	for (const peer of peers) {
		if (peer.connectionPath === "direct") return "direct";
		if (peer.connectionPath === "relay") relay = true;
		else unknown = true;
	}
	if (relay) return "relay";
	if (unknown) return "unknown";
	return "unknown";
}

export function summarizeSwarm(peers: readonly SharePeer[]): SwarmSummary {
	const connected = peers.filter(
		(peer) => peer.connectionPath !== "unknown",
	).length;
	const filledDots = Math.min(connected, MAX_DOTS);
	const hollowDots = Math.min(peers.length - connected, MAX_DOTS - filledDots);
	return {
		devices: peers.length,
		connected,
		direction: aggregateDirection(peers),
		path: aggregatePath(peers),
		filledDots,
		hollowDots,
		hiddenDevices: Math.max(0, peers.length - filledDots - hollowDots),
	};
}

/** `●○` style dot run for the summary, without the `+N` suffix. */
export function dotGlyphs(summary: SwarmSummary): string {
	return `${"●".repeat(summary.filledDots)}${"○".repeat(summary.hollowDots)}`;
}
