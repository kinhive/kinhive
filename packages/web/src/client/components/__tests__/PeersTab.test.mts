// Spec: specs/authorization.md § "Whitelist Enforcement"
// @vitest-environment happy-dom
import { mount } from "ripple";
import { describe, expect, it, vi } from "vitest";

import { PeersTab } from "../PeersTab.tsrx";

function mountPeersTab(props: {
	peers: {
		peerId: string;
		connectionPath: string;
		transferDirection: string;
		syncState: string;
		shareCount: number;
	}[];
	peersLoading: boolean;
	peersError: string | null;
	onRevokePeer: (peerId: string) => void;
}) {
	const target = document.createElement("div");
	mount(PeersTab, { target, props });
	return target;
}

describe("PeersTab", () => {
	const mockPeers = [
		{
			peerId: "b".repeat(64),
			connectionPath: "relay",
			transferDirection: "inbound",
			syncState: "syncing",
			shareCount: 2,
		},
		{
			peerId: "c".repeat(64),
			connectionPath: "direct",
			transferDirection: "outbound",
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
		expect(el.textContent).toContain("People");
	});

	it("shows loading message", () => {
		const el = mountPeersTab({
			peers: [],
			peersLoading: true,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		expect(el.textContent).toContain("Loading...");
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
		expect(el.textContent).toContain("No one connected yet.");
	});

	it("renders peer entries", () => {
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		expect(el.textContent).toContain("b".repeat(64));
		expect(el.textContent).toContain("2 shares");
		expect(el.textContent).toContain("c".repeat(64));
		expect(el.textContent).toContain("1 shares");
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
		expect(buttons[0]?.textContent).toContain("Remove access");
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
