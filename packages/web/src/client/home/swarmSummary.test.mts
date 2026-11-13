import { describe, expect, it } from "vitest";

import type { SharePeer } from "../api-contracts.mts";
import {
	directionGlyph,
	dotGlyphs,
	MAX_DOTS,
	pathGlyph,
	summarizeSwarm,
} from "./swarmSummary.mts";

function peer(overrides: Partial<SharePeer> = {}): SharePeer {
	return {
		peerId: "peer-1",
		capability: "Read",
		connectionPath: "direct",
		syncState: "completed",
		transferDirection: "upload",
		...overrides,
	};
}

// Spec: specs/ui-components.md § "Swarm Chip" [SWARM-001, SWARM-002]
describe("summarizeSwarm", () => {
	it("reports no devices for an empty folder", () => {
		const summary = summarizeSwarm([]);
		expect(summary).toMatchObject({
			devices: 0,
			connected: 0,
			direction: "idle",
			path: "unknown",
			filledDots: 0,
			hollowDots: 0,
			hiddenDevices: 0,
		});
		expect(dotGlyphs(summary)).toBe("");
	});

	it("counts a known transport as connected and an unknown one as authorized only", () => {
		const summary = summarizeSwarm([
			peer({ peerId: "a", connectionPath: "direct" }),
			peer({ peerId: "b", connectionPath: "unknown" }),
		]);
		expect(summary.devices).toBe(2);
		expect(summary.connected).toBe(1);
		expect(dotGlyphs(summary)).toBe("●○");
	});

	it("aggregates direction: any upload plus any download is two-way", () => {
		expect(
			summarizeSwarm([peer({ transferDirection: "upload" })]).direction,
		).toBe("upload");
		expect(
			summarizeSwarm([peer({ transferDirection: "download" })]).direction,
		).toBe("download");
		expect(
			summarizeSwarm([
				peer({ peerId: "a", transferDirection: "upload" }),
				peer({ peerId: "b", transferDirection: "download" }),
			]).direction,
		).toBe("bidirectional");
		expect(
			summarizeSwarm([peer({ transferDirection: "idle" })]).direction,
		).toBe("idle");
	});

	it("reports the best path: one direct device makes the folder direct", () => {
		expect(
			summarizeSwarm([
				peer({ peerId: "a", connectionPath: "relay" }),
				peer({ peerId: "b", connectionPath: "direct" }),
			]).path,
		).toBe("direct");
		expect(
			summarizeSwarm([
				peer({ peerId: "a", connectionPath: "relay" }),
				peer({ peerId: "b", connectionPath: "unknown" }),
			]).path,
		).toBe("relay");
		expect(summarizeSwarm([peer({ connectionPath: "unknown" })]).path).toBe(
			"unknown",
		);
	});

	it("caps the dots and reports the hidden devices", () => {
		const peers = Array.from({ length: 7 }, (_, index) =>
			peer({ peerId: `p-${index}`, connectionPath: "direct" }),
		);
		const summary = summarizeSwarm(peers);
		expect(summary.filledDots).toBe(MAX_DOTS);
		expect(summary.hollowDots).toBe(0);
		expect(summary.hiddenDevices).toBe(7 - MAX_DOTS);
		expect(dotGlyphs(summary)).toBe("●".repeat(MAX_DOTS));
	});

	it("keeps filled plus hollow within the dot budget", () => {
		const peers = [
			peer({ peerId: "a", connectionPath: "direct" }),
			peer({ peerId: "b", connectionPath: "direct" }),
			peer({ peerId: "c", connectionPath: "unknown" }),
			peer({ peerId: "d", connectionPath: "unknown" }),
		];
		const summary = summarizeSwarm(peers);
		expect(summary.filledDots + summary.hollowDots).toBeLessThanOrEqual(
			MAX_DOTS,
		);
		expect(summary.hiddenDevices).toBe(1);
		expect(dotGlyphs(summary)).toBe("●●○");
	});
});

// Spec: specs/ui-components.md § "Swarm Chip" [SWARM-003]
describe("swarm glyphs", () => {
	it("gives every direction and path its own glyph", () => {
		expect(directionGlyph("upload")).toBe("▲");
		expect(directionGlyph("download")).toBe("▼");
		expect(directionGlyph("bidirectional")).toBe("⇅");
		expect(directionGlyph("idle")).toBe("—");
		expect(pathGlyph("direct")).toBe("⇄");
		expect(pathGlyph("relay")).toBe("↻");
		expect(pathGlyph("unknown")).toBe("?");
	});

	it("never reuses a glyph between the two dimensions", () => {
		const directions = new Set(
			(["upload", "download", "bidirectional", "idle"] as const).map(
				directionGlyph,
			),
		);
		const paths = new Set(
			(["direct", "relay", "unknown"] as const).map(pathGlyph),
		);
		for (const glyph of paths) {
			expect(directions.has(glyph), glyph).toBe(false);
		}
	});
});
