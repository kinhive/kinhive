// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import type { IssuedTicket, NodeInfo, Share } from "../../api-contracts.mts";
import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { OverviewTab } from "../OverviewTab.tsrx";

function mountOverviewTab(props: {
	shares: Share[];
	nodeInfo: NodeInfo | null;
	nodeInfoError: string | null;
	issuedTickets: IssuedTicket[];
	onShowAllFolders?: () => void;
}) {
	const target = document.createElement("div");
	mountComponent(OverviewTab, {
		target,
		props: { onShowAllFolders: vi.fn(), ...props },
	});
	return target;
}

// Spec: specs/ui-components.md § "Overview Tab"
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

	it("shows the empty folders state", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
		});
		expect(el.textContent).toContain(t("list.emptyTitle"));
	});
});
