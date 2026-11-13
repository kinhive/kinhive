// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it } from "vitest";

import type { SharePeer } from "../../api-contracts.mts";
import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { SwarmChip } from "../SwarmChip.tsrx";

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

function mount(folderName: string, peers: SharePeer[]) {
	const target = document.createElement("div");
	mountComponent(SwarmChip, { target, props: { folderName, peers } });
	flushSync();
	return target;
}

// Spec: specs/ui-components.md § "Swarm Chip" [SWARM-001, SWARM-002]
describe("SwarmChip", () => {
	it("says so when the folder has no devices", () => {
		const el = mount("Docs", []);
		expect(el.textContent).toContain(t("swarm.none"));
		expect(
			el.querySelector('[data-testid="SwarmChip"]')?.getAttribute("aria-label"),
		).toBe(`Docs: ${t("swarm.none")}`);
	});

	it("draws filled and hollow dots for connected and authorized devices", () => {
		const el = mount("Docs", [
			peer({ peerId: "a", connectionPath: "direct" }),
			peer({ peerId: "b", connectionPath: "unknown" }),
		]);
		expect(el.textContent).toContain("●○");
	});

	it("draws the direction and path glyphs", () => {
		const el = mount("Docs", [peer({ transferDirection: "download" })]);
		expect(el.textContent).toContain("▼");
		expect(el.textContent).toContain("⇄");
	});

	it("spells every dimension out in the accessible name", () => {
		const el = mount("Docs", [
			peer({
				peerId: "a",
				connectionPath: "relay",
				transferDirection: "upload",
			}),
		]);
		const label = el
			.querySelector('[data-testid="SwarmChip"]')
			?.getAttribute("aria-label");
		expect(label).toContain("Docs");
		expect(label).toContain(t("dir.upload"));
		expect(label).toContain(t("conn.relay"));
	});

	it("never relies on colour: the visible text names the state", () => {
		const el = mount("Docs", []);
		// The empty state is words, not a grey dot.
		expect(el.textContent?.trim()).toBe(t("swarm.none"));
	});

	it("caps the dots and shows the hidden device count", () => {
		const peers = Array.from({ length: 5 }, (_, index) =>
			peer({ peerId: `p-${index}` }),
		);
		const el = mount("Docs", peers);
		expect(el.textContent).toContain("+2");
	});

	it("carries the aggregated path and direction as data attributes for the table", () => {
		const el = mount("Docs", [
			peer({
				peerId: "a",
				connectionPath: "relay",
				transferDirection: "upload",
			}),
			peer({
				peerId: "b",
				connectionPath: "relay",
				transferDirection: "download",
			}),
		]);
		const chip = el.querySelector('[data-testid="SwarmChip"]');
		expect(chip?.getAttribute("data-path")).toBe("relay");
		expect(chip?.getAttribute("data-direction")).toBe("bidirectional");
	});
});
