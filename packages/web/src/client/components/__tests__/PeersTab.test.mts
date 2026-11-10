// Spec: specs/authorization.md § "Whitelist Enforcement"
// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import type { PeerSession } from "../../api-contracts.mts";
import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { PeersTab } from "../PeersTab.tsrx";

function mountPeersTab(props: {
	peers: PeerSession[];
	peersLoading: boolean;
	peersError: string | null;
	onRevokePeer: (peerId: string) => void;
}) {
	const target = document.createElement("div");
	mountComponent(PeersTab, { target, props });
	return target;
}

describe("PeersTab", () => {
	const mockPeers: PeerSession[] = [
		{
			peerId: "b".repeat(64),
			connectionPath: "relay",
			transferDirection: "download",
			syncState: "syncing",
			shareCount: 2,
		},
		{
			peerId: "c".repeat(64),
			connectionPath: "direct",
			transferDirection: "upload",
			syncState: "idle",
			shareCount: 1,
		},
	];

	it("renders heading", () => {
		const el = mountPeersTab({
			peers: [],
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		expect(el.textContent).toContain(t("nav.people"));
	});

	it("shows loading message", () => {
		const el = mountPeersTab({
			peers: [],
			peersLoading: true,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		expect(el.textContent).toContain(t("app.loading"));
	});

	it("shows error message", () => {
		const el = mountPeersTab({
			peers: [],
			peersLoading: false,
			peersError: "Network error",
			onRevokePeer: vi.fn(),
		});
		expect(el.textContent).toContain("Network error");
	});

	it("shows empty message when no peers", () => {
		const el = mountPeersTab({
			peers: [],
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		expect(el.textContent).toContain(t("peers.empty"));
	});

	it("renders peer entries", () => {
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		expect(el.textContent).toContain("b".repeat(64));
		expect(el.textContent).toContain(`2 ${t("peers.shareCount")}`);
		expect(el.textContent).toContain("c".repeat(64));
		expect(el.textContent).toContain(`1 ${t("peers.shareCount")}`);
	});

	it("renders revoke buttons for each peer", () => {
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		const buttons = el.querySelectorAll("button");
		expect(buttons.length).toBe(2);
		expect(buttons[0]?.textContent).toContain(t("people.revoke"));
	});

	it("calls onRevokePeer when revoke is clicked", () => {
		const onRevoke = vi.fn();
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			onRevokePeer: onRevoke,
		});
		const button = el.querySelector("button") as HTMLButtonElement;
		button.click();
		expect(onRevoke).toHaveBeenCalledWith("b".repeat(64));
	});
});
