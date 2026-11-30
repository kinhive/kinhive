// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { PeerSession, PeerTrustSummary } from "../../api-contracts.mts";
import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import {
	PeersTabHarness,
	recordedRenames,
	resetRecordedRenames,
} from "../../testUtils/PeersTabHarness.tsrx";
import { PeersTab } from "../PeersTab.tsrx";

const PEER_A = "b".repeat(64);
const PEER_B = "c".repeat(64);

function mountPeersTab(props: {
	peers: PeerSession[];
	peersLoading: boolean;
	peersError: string | null;
	trustPeers?: PeerTrustSummary[];
	shareNames?: Record<string, string>;
	onRevokePeer: (peerId: string) => void;
	onRenamePeer?: (peerId: string, label: string | null) => Promise<void>;
	onSetNewSpaceDefault?: (peerId: string, include: boolean) => Promise<void>;
	onRevokeBundle?: (peerId: string, bundleId: string) => Promise<void>;
}) {
	const target = document.createElement("div");
	mountComponent(PeersTab, {
		target,
		props: {
			trustPeers: [],
			shareNames: {},
			onRenamePeer: async () => {},
			onSetNewSpaceDefault: async () => {},
			onRevokeBundle: async () => {},
			...props,
		},
	});
	return target;
}

function mountHarness(initialPeers: PeerSession[], failRename?: string) {
	const target = document.createElement("div");
	mountComponent(PeersTabHarness, {
		target,
		props: { initialPeers, failRename } as never,
	});
	return target;
}

function click(el: HTMLElement) {
	flushSync(() => {
		el.click();
	});
}

/** Click and let the handler's awaited promise settle before asserting. */
async function clickAndSettle(el: HTMLElement) {
	flushSync(() => {
		el.click();
	});
	await Promise.resolve();
	await Promise.resolve();
	flushSync();
}

function typeInto(input: HTMLInputElement, value: string) {
	flushSync(() => {
		input.value = value;
		input.dispatchEvent(new Event("input", { bubbles: true }));
	});
}

function renameButton(target: HTMLElement): HTMLButtonElement {
	const button = [...target.querySelectorAll("button")].find((candidate) =>
		candidate.textContent?.includes(t("peers.nameEdit")),
	);
	if (!button) throw new Error("rename control not rendered");
	return button as HTMLButtonElement;
}

function saveButton(target: HTMLElement): HTMLButtonElement {
	const button = [...target.querySelectorAll("button")].find((candidate) =>
		candidate.textContent?.includes(t("peers.nameSave")),
	);
	if (!button) throw new Error("save control not rendered");
	return button as HTMLButtonElement;
}

function nameInput(target: HTMLElement): HTMLInputElement {
	const input = target.querySelector("input[type=text]");
	if (!input) throw new Error("name field not rendered");
	return input as HTMLInputElement;
}

describe("PeersTab", () => {
	const mockPeers: PeerSession[] = [
		{
			peerId: PEER_A,
			connectionPath: "relay",
			transferDirection: "download",
			syncState: "syncing",
			shareCount: 2,
		},
		{
			peerId: PEER_B,
			connectionPath: "direct",
			transferDirection: "upload",
			syncState: "idle",
			shareCount: 1,
		},
	];

	afterEach(() => {
		resetRecordedRenames();
	});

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
		expect(el.textContent).toContain(`2 ${t("peers.shareCount")}`);
		expect(el.textContent).toContain(`1 ${t("peers.shareCount")}`);
	});

	// Spec: specs/ui-components.md § "Peers Tab" [PEERTAB-002]
	it("renders the display name and falls back to the short id", () => {
		const el = mountPeersTab({
			peers: [{ ...mockPeers[0], displayName: "Laptop Ani" }, mockPeers[1]],
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
		});

		expect(el.textContent).toContain("Laptop Ani");
		expect(el.textContent).toContain("cccccccccc...cccc");
		expect(el.textContent).not.toContain(PEER_A);
		expect(el.textContent).not.toContain(PEER_B);
	});

	it("renders revoke buttons for each peer", () => {
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		const buttons = [...el.querySelectorAll("button")].filter((candidate) =>
			candidate.textContent?.includes(t("people.revoke")),
		);
		expect(buttons.length).toBe(2);
	});

	it("states what a revocation leaves on the other side", () => {
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
		});
		expect(el.textContent).toContain(t("people.revokeScope"));
	});

	it("calls onRevokePeer when revoke is clicked", () => {
		const onRevoke = vi.fn();
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			onRevokePeer: onRevoke,
		});
		const button = [...el.querySelectorAll("button")].find((candidate) =>
			candidate.textContent?.includes(t("people.revoke")),
		) as HTMLButtonElement;
		click(button);
		expect(onRevoke).toHaveBeenCalledWith(PEER_A);
	});

	// Spec: specs/ui-components.md § "Peers Tab" [PEERTAB-002]
	it("renames a peer without leaving the tab", async () => {
		const el = mountHarness(mockPeers);

		expect(el.textContent).toContain(t("nav.people"));
		expect(el.textContent).toContain("bbbbbbbbbb...bbbb");

		click(renameButton(el));
		expect(nameInput(el).value).toBe("");

		typeInto(nameInput(el), "  Laptop Ani  ");
		await clickAndSettle(saveButton(el));

		expect(recordedRenames()).toEqual([
			{ peerId: PEER_A, label: "Laptop Ani" },
		]);
		// The row shows the new name and the tab is still the same element: the
		// list was re-read, not the page or the tab re-mounted.
		expect(el.textContent).toContain("Laptop Ani");
		expect(el.textContent).toContain(t("nav.people"));
		expect(el.querySelector("input[type=text]")).toBeNull();
		expect(el.textContent).not.toContain(PEER_A);
	});

	it("refuses an empty name without calling the host", () => {
		const el = mountHarness(mockPeers);

		click(renameButton(el));
		typeInto(nameInput(el), "   ");
		click(saveButton(el));

		expect(recordedRenames()).toEqual([]);
		expect(el.textContent).toContain(t("peers.nameRequired"));
		expect(el.querySelector("input[type=text]")).not.toBeNull();
	});

	it("reports a failed rename and keeps the field open", async () => {
		const el = mountHarness(mockPeers, "API Error: 400 Bad Request");

		click(renameButton(el));
		typeInto(nameInput(el), "Laptop Ani");
		await clickAndSettle(saveButton(el));

		expect(el.textContent).toContain("API Error: 400 Bad Request");
		expect(el.querySelector("input[type=text]")).not.toBeNull();
	});

	// Spec: specs/ui-components.md § "Peers Tab" [PEERTAB-003]
	it("renders the granted Spaces, their bundle and the creation-time default", () => {
		const trustPeers: PeerTrustSummary[] = [
			{
				granteeNodeId: PEER_A,
				includeInNewSpaces: true,
				grants: [
					{
						spaceId: "space-alpha",
						canDiscover: true,
						canSyncFrom: true,
						bundleId: "bundle-1234567890",
					},
					{
						spaceId: "space-beta",
						canDiscover: true,
						canSyncFrom: true,
						bundleId: "bundle-1234567890",
					},
					{
						spaceId: "space-gamma",
						canDiscover: true,
						canSyncFrom: false,
						bundleId: "new-space:space-gamma",
					},
					{
						spaceId: "space-delta",
						canDiscover: true,
						canSyncFrom: false,
						bundleId: null,
					},
				],
			},
		];
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			trustPeers,
			shareNames: {
				"space-alpha": "Alpha docs",
				"space-beta": "Beta docs",
				"space-gamma": "Gamma docs",
			},
			onRevokePeer: vi.fn(),
		});

		// One group per bundle, naming every Space it created.
		expect(el.textContent).toContain("Alpha docs, Beta docs");
		expect(el.textContent).toContain(`${t("peers.bundle")} bundle-1`);
		expect(el.textContent).toContain("Gamma docs");
		expect(el.textContent).toContain(t("peers.creationDefault"));
		// A Space the listing has no name for falls back to its short id.
		expect(el.textContent).toContain("space-de");
		expect(el.textContent).not.toContain("space-delta");
		expect(el.textContent).toContain(t("peers.singleGrant"));

		// The toggle state is rendered per peer, and only the toggled peer has it on.
		const toggles = [
			...el.querySelectorAll("input[type=checkbox]"),
		] as HTMLInputElement[];
		expect(toggles.length).toBe(2);
		expect(toggles[0].checked).toBe(true);
		expect(toggles[1].checked).toBe(false);
	});

	// Spec: specs/ui-components.md § "Peers Tab" [PEERTAB-003]
	it("stores the creation-time default when the toggle is flipped", async () => {
		const onSetNewSpaceDefault = vi.fn(async () => {});
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			onRevokePeer: vi.fn(),
			onSetNewSpaceDefault,
		});
		const toggles = [
			...el.querySelectorAll("input[type=checkbox]"),
		] as HTMLInputElement[];

		flushSync(() => {
			toggles[1].checked = true;
			toggles[1].dispatchEvent(new Event("input", { bubbles: true }));
		});
		await Promise.resolve();
		await Promise.resolve();
		flushSync();

		expect(onSetNewSpaceDefault).toHaveBeenCalledWith(PEER_B, true);
	});

	// Spec: specs/ui-components.md § "Peers Tab" [PEERTAB-003]
	it("revokes a whole bundle from the peer row", async () => {
		const onRevokeBundle = vi.fn(async () => {});
		const el = mountPeersTab({
			peers: mockPeers,
			peersLoading: false,
			peersError: null,
			trustPeers: [
				{
					granteeNodeId: PEER_A,
					includeInNewSpaces: false,
					grants: [
						{
							spaceId: "space-alpha",
							canDiscover: true,
							canSyncFrom: true,
							bundleId: "bundle-abcdef123456",
						},
						{
							spaceId: "space-beta",
							canDiscover: true,
							canSyncFrom: true,
							bundleId: "bundle-abcdef123456",
						},
					],
				},
			],
			onRevokePeer: vi.fn(),
			onRevokeBundle,
		});
		const revoke = [...el.querySelectorAll("button")].find((candidate) =>
			candidate.textContent?.includes(t("peers.revokeBundle")),
		) as HTMLButtonElement;
		expect(revoke).toBeTruthy();

		await clickAndSettle(revoke);
		expect(onRevokeBundle).toHaveBeenCalledWith(PEER_A, "bundle-abcdef123456");
	});
});
