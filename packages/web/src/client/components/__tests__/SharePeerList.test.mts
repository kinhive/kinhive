// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { SharePeerList } from "../SharePeerList.tsrx";

describe("SharePeerList", () => {
	it("renders friendly empty access guidance", () => {
		const target = document.createElement("div");
		mountComponent(SharePeerList, {
			target,
			props: { peers: [], onRevoke: vi.fn() },
		});
		expect(target.textContent).toContain("Only you have access");
		expect(target.textContent).toContain("Create a link below");
	});

	it("renders deterministic avatars and friendly peer status", () => {
		const onCapabilityChange = vi.fn();
		const target = document.createElement("div");
		mountComponent(SharePeerList, {
			target,
			props: {
				peers: [
					{
						peerId: "peer-alpha-1234567890",
						capability: "Read",
						connectionPath: "relay",
						transferDirection: "download",
						syncState: "completed",
					},
				],
				onRevoke: vi.fn(),
				onCapabilityChange,
			},
		});
		expect(target.textContent).toContain("PE");
		expect(target.textContent).toContain(
			`${t("peers.person")} peer-alpha...7890`,
		);
		expect(target.textContent).toContain(
			`${t("access.view")} · ${t("sync.upToDate")}`,
		);
		expect(target.textContent).toContain(
			`${t("conn.relay")} · ${t("dir.download")}`,
		);
	});

	it("renders directional trust toggles when onTrustChange is provided", () => {
		const onTrustChange = vi.fn();
		const target = document.createElement("div");
		mountComponent(SharePeerList, {
			target,
			props: {
				peers: [
					{
						peerId: "peer-trust-1",
						capability: "Write",
						connectionPath: "direct",
						transferDirection: "bidirectional",
						syncState: "syncing",
					},
				],
				onRevoke: vi.fn(),
				trustCapsByPeer: {
					"peer-trust-1": {
						canDiscover: true,
						canSyncFrom: false,
						canAnnounceTo: false,
					},
				},
				onTrustChange,
			},
		});
		expect(target.textContent).toContain("Discoverable");
		expect(target.textContent).toContain("Sync from us");
		expect(target.textContent).toContain("Announce to");
		const checkboxes = target.querySelectorAll<HTMLInputElement>(
			'input[type="checkbox"]',
		);
		expect(checkboxes.length).toBe(3);
		expect(checkboxes[0]?.checked).toBe(true);
		expect(checkboxes[1]?.checked).toBe(false);
		expect(checkboxes[2]?.checked).toBe(false);
	});
});
