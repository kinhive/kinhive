// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import type {
	IssuedTicket,
	NodeInfo,
	Share,
	SharePeer,
} from "../../api-contracts.mts";
import type { AttentionQueue as Queue } from "../../home/attentionQueue.mts";
import { t, tf } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { OverviewTab } from "../OverviewTab.tsrx";

const EMPTY_QUEUE: Queue = { items: [], overflow: 0, total: 0 };

function mountOverviewTab(props: {
	shares: Share[];
	nodeInfo: NodeInfo | null;
	nodeInfoError: string | null;
	issuedTickets: IssuedTicket[];
	queue?: Queue;
	peersByShare?: Record<string, SharePeer[]>;
	lastSyncedAt?: number | null;
	onShowAllFolders?: () => void;
	onOpenFolder?: (shareId: string) => void;
	onShowInvites?: () => void;
	onShowNetwork?: () => void;
	onShareFolder?: () => void;
	onAddFromLink?: () => void;
}) {
	const target = document.createElement("div");
	mountComponent(OverviewTab, {
		target,
		props: {
			onShowAllFolders: vi.fn(),
			onOpenFolder: vi.fn(),
			onShowInvites: vi.fn(),
			onShowNetwork: vi.fn(),
			onShareFolder: vi.fn(),
			onAddFromLink: vi.fn(),
			peersByShare: {},
			lastSyncedAt: null,
			queue: EMPTY_QUEUE,
			...props,
		},
	});
	return target;
}

// Spec: specs/ui-components.md § "Overview Tab" [HOME-001, HOME-002, HOME-003]
describe("OverviewTab", () => {
	const mockNodeInfo = {
		nodeId: "a".repeat(64),
		nodeAddr: {
			nodeId: "a".repeat(64),
			relayUrl: "https://relay.example.com",
			addresses: ["1.2.3.4"],
		},
		activeWatchers: 3,
		whitelistedPeers: 2,
		build: { version: "0.1.0", commit: "dev" },
	} satisfies NodeInfo;

	const mockShare = (id: string, name: string): Share => ({
		id,
		name,
		capability: "Write",
		createdAt: null,
		rootPath: null,
	});

	const mockIssuedTickets: IssuedTicket[] = [
		{
			id: "t1",
			mode: "Read",
			status: "pending",
			shareId: "share1",
			constraints: [],
			constraintsLabel: "single use",
			createdAt: "2024-01-15T10:30:00Z",
			expiresAt: null,
			useCount: 0,
			ticket: "docabc123",
		},
		{
			id: "t2",
			mode: "Read",
			status: "revoked",
			shareId: "share2",
			constraints: [],
			constraintsLabel: "single use",
			createdAt: "2024-01-15T10:30:00Z",
			expiresAt: null,
			useCount: 0,
			ticket: "docdef456",
		},
	];

	it("renders the status line before the folder list", () => {
		const el = mountOverviewTab({
			shares: [mockShare("s1", "share1")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: mockIssuedTickets,
		});
		const text = el.textContent ?? "";
		const statusIndex = text.indexOf(t("overview.online"));
		const foldersIndex = text.indexOf(t("nav.folders"));
		expect(statusIndex).toBeGreaterThanOrEqual(0);
		expect(foldersIndex).toBeGreaterThan(statusIndex);
	});

	it("shows folder count and pending count on the status line", () => {
		const el = mountOverviewTab({
			shares: [mockShare("s1", "share1")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: mockIssuedTickets,
		});
		expect(el.textContent).toContain(`${t("overview.folders")}: 1`);
		expect(el.textContent).toContain(`${t("overview.pending")}: 1`);
	});

	it("falls back to offline and checking labels", () => {
		const offline = mountOverviewTab({
			shares: [],
			nodeInfo: null,
			nodeInfoError: "Connection refused",
			issuedTickets: [],
		});
		expect(offline.textContent).toContain(t("overview.offline"));

		const checking = mountOverviewTab({
			shares: [],
			nodeInfo: null,
			nodeInfoError: null,
			issuedTickets: [],
		});
		expect(checking.textContent).toContain(t("overview.checking"));
	});

	it("lists at most three folders with a link to the full list", () => {
		const onShowAllFolders = vi.fn();
		const el = mountOverviewTab({
			shares: [
				mockShare("s1", "first"),
				mockShare("s2", "second"),
				mockShare("s3", "third"),
				mockShare("s4", "fourth"),
			],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			onShowAllFolders,
		});
		expect(el.textContent).toContain("first");
		expect(el.textContent).toContain("second");
		expect(el.textContent).toContain("third");
		expect(el.textContent).not.toContain("fourth");

		const allFolders = Array.from(el.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("overview.allFolders"),
		) as HTMLButtonElement;
		expect(allFolders).toBeDefined();
		allFolders.click();
		expect(onShowAllFolders).toHaveBeenCalledTimes(1);
	});

	it("collapses technical details by default and keeps device info inside", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
		});
		const details = el.querySelector("details");
		expect(details).not.toBeNull();
		expect(details?.open).toBe(false);
		expect(details?.querySelector("summary")?.textContent).toContain(
			t("device.tech"),
		);
		expect(details?.textContent).toContain("a".repeat(64));
		expect(details?.textContent).toContain("https://relay.example.com");
		expect(details?.textContent).toContain(`${t("overview.watchers")}: 3`);
	});

	it("renders device headings from the dictionary", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
		});
		const headings = [...el.querySelectorAll("h2, h3")].map((h) =>
			h.textContent?.trim(),
		);
		expect(headings).toContain(t("device.this"));
		expect(headings).toContain(t("device.id"));
	});

	it("shows error when nodeInfoError is set", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: null,
			nodeInfoError: "Connection refused",
			issuedTickets: [],
		});
		expect(el.textContent).toContain("Connection refused");
	});

	it("shows fetching message when neither nodeInfo nor error", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: null,
			nodeInfoError: null,
			issuedTickets: [],
		});
		expect(el.textContent).toContain(t("overview.fetching"));
	});

	it("shows the fresh-node state instead of an empty folder list", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
		});
		// A reachable node that owns nothing is a fresh node, not a broken list:
		// it gets the "Start here" block with the two primary actions
		// (specs/ui-components.md § "Empty and Degraded States").
		expect(el.querySelector('[data-testid="FreshNode"]')).not.toBeNull();
		expect(el.textContent).toContain(t("overview.freshTitle"));
		expect(el.textContent).not.toContain(t("list.emptyTitle"));
	});

	// Spec: specs/ui-components.md § "Attention Queue" [ATTN-001]
	it("renders the attention queue above the folder list", () => {
		const el = mountOverviewTab({
			shares: [mockShare("s1", "first")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			queue: {
				items: [
					{
						key: "conflict:s1",
						kind: "conflict",
						shareId: "s1",
						shareName: "first",
						count: 2,
						detail: "",
						action: "resolve",
						at: Date.now(),
					},
				],
				overflow: 0,
				total: 1,
			},
		});
		const text = el.textContent ?? "";
		expect(text.indexOf(t("attention.title"))).toBeGreaterThan(-1);
		expect(text.indexOf(t("attention.title"))).toBeLessThan(
			text.indexOf(t("nav.folders")),
		);
	});

	// Spec: specs/ui-components.md § "Attention Queue" [ATTN-002]
	it("draws no queue at all when nothing needs attention", () => {
		const el = mountOverviewTab({
			shares: [mockShare("s1", "first")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
		});
		expect(el.querySelector('[data-testid="AttentionQueue"]')).toBeNull();
		expect(el.textContent).not.toContain(t("attention.title"));
	});

	// Spec: specs/ui-components.md § "Swarm Chip" [SWARM-001]
	it("renders a swarm chip in every folder row", () => {
		const el = mountOverviewTab({
			shares: [mockShare("s1", "first"), mockShare("s2", "second")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			peersByShare: {
				s1: [
					{
						peerId: "peer-a",
						capability: "Read",
						connectionPath: "direct",
						syncState: "completed",
						transferDirection: "upload",
					},
				],
			},
		});
		const chips = el.querySelectorAll('[data-testid="SwarmChip"]');
		expect(chips).toHaveLength(2);
		expect(chips[0].getAttribute("aria-label")).toContain("first");
		expect(chips[0].textContent).toContain("●");
		expect(chips[1].textContent).toContain(t("swarm.none"));
	});

	// Spec: specs/ui-components.md § "Empty and Degraded States" [HOME-001]
	it("offers the two primary actions on a fresh node", () => {
		const onShareFolder = vi.fn();
		const onAddFromLink = vi.fn();
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			onShareFolder,
			onAddFromLink,
		});
		expect(el.querySelector('[data-testid="FreshNode"]')).not.toBeNull();
		const shareButton = Array.from(el.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("action.shareFolder"),
		) as HTMLButtonElement;
		const joinButton = Array.from(el.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("action.addFromLink"),
		) as HTMLButtonElement;
		expect(shareButton).toBeDefined();
		expect(joinButton).toBeDefined();
		shareButton.click();
		joinButton.click();
		expect(onShareFolder).toHaveBeenCalledTimes(1);
		expect(onAddFromLink).toHaveBeenCalledTimes(1);
	});

	// Spec: specs/ui-components.md § "Empty and Degraded States" [HOME-001]
	it("keeps the fresh-node state off a node that never answered", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: null,
			nodeInfoError: "Connection refused",
			issuedTickets: [],
		});
		expect(el.querySelector('[data-testid="FreshNode"]')).toBeNull();
	});

	// Spec: specs/ui-components.md § "Empty and Degraded States" [HOME-003]
	it("shows the no-devices banner when the node owns folders but no device is connected", () => {
		const el = mountOverviewTab({
			shares: [mockShare("s1", "first")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
		});
		expect(el.querySelector('[data-testid="NoDevicesBanner"]')).not.toBeNull();
	});

	// Spec: specs/ui-components.md § "Empty and Degraded States" [HOME-003]
	it("hides the no-devices banner once a device has access", () => {
		const el = mountOverviewTab({
			shares: [mockShare("s1", "first")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			peersByShare: {
				s1: [
					{
						peerId: "peer-a",
						capability: "Read",
						connectionPath: "direct",
						syncState: "completed",
						transferDirection: "upload",
					},
				],
			},
		});
		expect(el.querySelector('[data-testid="NoDevicesBanner"]')).toBeNull();
	});

	// Spec: specs/ui-components.md § "Empty and Degraded States" [HOME-002]
	it("shows a degraded banner naming the last known state", () => {
		const el = mountOverviewTab({
			shares: [mockShare("s1", "first")],
			nodeInfo: null,
			nodeInfoError: "Connection refused",
			issuedTickets: [],
			lastSyncedAt: Date.parse("2026-11-13T10:15:00Z"),
		});
		const banner = el.querySelector('[data-testid="DegradedBanner"]');
		expect(banner).not.toBeNull();
		expect(banner?.textContent).toContain(
			new Date(Date.parse("2026-11-13T10:15:00Z")).toLocaleTimeString(),
		);
	});

	it("opens the network view from the health line", () => {
		const onShowNetwork = vi.fn();
		const el = mountOverviewTab({
			shares: [mockShare("s1", "first")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			onShowNetwork,
		});
		const network = Array.from(el.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("overview.network"),
		) as HTMLButtonElement;
		expect(network).toBeDefined();
		network.click();
		expect(onShowNetwork).toHaveBeenCalledTimes(1);
	});

	it("opens a folder from its row", () => {
		const onOpenFolder = vi.fn();
		const el = mountOverviewTab({
			shares: [mockShare("s1", "first")],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			onOpenFolder,
		});
		const row = Array.from(el.querySelectorAll("button")).find((button) =>
			button.textContent?.includes("first"),
		) as HTMLButtonElement;
		row.click();
		expect(onOpenFolder).toHaveBeenCalledWith("s1");
	});

	it("counts only pending invites on the status line", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: mockIssuedTickets,
		});
		expect(el.textContent).toContain(`${t("overview.pending")}: 1`);
		expect(tf("attention.summary", { count: 0 })).toBeTruthy();
	});
});
