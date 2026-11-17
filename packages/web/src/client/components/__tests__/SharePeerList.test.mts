// Spec: specs/ui-components.md § "Peers Tab" [PEERTAB-002]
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
		expect(target.textContent).toContain(t("peers.emptyTitle"));
		expect(target.textContent).toContain(t("peers.emptyBody"));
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

	it("renders the display name and falls back to the short id", () => {
		const named = document.createElement("div");
		mountComponent(SharePeerList, {
			target: named,
			props: {
				peers: [
					{
						peerId: "a".repeat(64),
						displayName: "Laptop Ani",
						capability: "Read",
						connectionPath: "direct",
						transferDirection: "upload",
						syncState: "completed",
					},
					{
						peerId: "peer-alpha-1234567890",
						capability: "Read",
						connectionPath: "relay",
						transferDirection: "download",
						syncState: "completed",
					},
				],
				onRevoke: vi.fn(),
			},
		});

		expect(named.textContent).toContain("Laptop Ani");
		expect(named.textContent).toContain(
			`${t("peers.person")} peer-alpha...7890`,
		);
		expect(named.textContent).not.toContain("a".repeat(64));
		expect(named.textContent).not.toContain("peer-alpha-1234567890");
	});

	it("states what a revocation leaves on the other side, only where revoke exists", () => {
		const withRevoke = document.createElement("div");
		mountComponent(SharePeerList, {
			target: withRevoke,
			props: { peers: [], onRevoke: vi.fn() },
		});
		expect(withRevoke.textContent).toContain(t("people.revokeScope"));

		const readOnly = document.createElement("div");
		mountComponent(SharePeerList, {
			target: readOnly,
			props: { peers: [] },
		});
		expect(readOnly.textContent).not.toContain(t("people.revokeScope"));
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
					},
				},
				onTrustChange,
			},
		});
		expect(target.textContent).toContain("Discoverable");
		expect(target.textContent).toContain("Sync from us");
		const checkboxes = target.querySelectorAll<HTMLInputElement>(
			'input[type="checkbox"]',
		);
		expect(checkboxes.length).toBe(2);
		expect(checkboxes[0]?.checked).toBe(true);
		expect(checkboxes[1]?.checked).toBe(false);
	});
});
