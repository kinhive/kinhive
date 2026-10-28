// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import type {
	IssuedTicket,
	JoinedTicket,
	NodeInfo,
	Share,
} from "../../api-contracts.mts";
import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { OverviewTab } from "../OverviewTab.tsrx";

function mountOverviewTab(props: {
	shares: Share[];
	nodeInfo: NodeInfo | null;
	nodeInfoError: string | null;
	issuedTickets: IssuedTicket[];
	joinedTickets: JoinedTicket[];
}) {
	const target = document.createElement("div");
	mountComponent(OverviewTab, { target, props });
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

	const mockShare: Share = {
		id: "s1",
		name: "share1",
		capability: "Write",
		createdAt: null,
		rootPath: null,
	};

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

	const mockJoinedTickets: JoinedTicket[] = [
		{
			id: "j1",
			shareId: "share1",
			joinedAt: "2024-01-15T10:30:00Z",
			ticket: "token-value",
		},
	];

	it("renders metric cards with counts", () => {
		const el = mountOverviewTab({
			shares: [mockShare],
			nodeInfo: null,
			nodeInfoError: null,
			issuedTickets: mockIssuedTickets,
			joinedTickets: mockJoinedTickets,
		});
		// Shares count
		expect(el.querySelector(".metric-value")?.textContent).toBe("1");
		// Pending issued tickets
		const metricValues = el.querySelectorAll(".metric-value");
		expect(metricValues[1]?.textContent).toBe("1"); // only 1 pending
		expect(metricValues[2]?.textContent).toBe("1"); // 1 joined
	});

	it("renders metric labels", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: null,
			nodeInfoError: null,
			issuedTickets: [],
			joinedTickets: [],
		});
		expect(el.textContent).toContain(t("nav.folders"));
		expect(el.textContent).toContain(t("nav.links"));
		expect(el.textContent).toContain(t("nav.shared"));
	});

	it("renders device headings from the dictionary", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			joinedTickets: [],
		});
		const headings = [...el.querySelectorAll("h2, h3")].map((h) =>
			h.textContent?.trim(),
		);
		expect(headings).toContain(t("device.this"));
		expect(headings).toContain(t("device.id"));
		expect(headings).toContain(t("device.tech"));
		expect(el.textContent).toContain("a".repeat(64));
		expect(el.textContent).toContain("https://relay.example.com");
		expect(el.textContent).toContain("3"); // activeWatchers
	});

	it("shows error when nodeInfoError is set", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: null,
			nodeInfoError: "Connection refused",
			issuedTickets: [],
			joinedTickets: [],
		});
		expect(el.textContent).toContain("Connection refused");
	});

	it("shows fetching message when neither nodeInfo nor error", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: null,
			nodeInfoError: null,
			issuedTickets: [],
			joinedTickets: [],
		});
		expect(el.textContent).toContain(t("overview.fetching"));
	});
});
