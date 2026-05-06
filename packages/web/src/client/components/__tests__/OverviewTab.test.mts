// @vitest-environment happy-dom
import { mount } from "ripple";
import { describe, expect, it } from "vitest";

import { OverviewTab } from "../OverviewTab.tsrx";

function mountOverviewTab(props: {
	shares: { id: string; name: string | null; capability: string }[];
	nodeInfo: {
		nodeId: string;
		nodeAddr: { relayUrl: string; addresses: string[] };
		activeWatchers: number;
		whitelistedPeers: number;
	} | null;
	nodeInfoError: string | null;
	issuedTickets: { id: string; status: string }[];
	joinedTickets: { id: string }[];
}) {
	const target = document.createElement("div");
	mount(OverviewTab, { target, props });
	return target;
}

// Spec: specs/ui-components.md § "Overview Tab"
describe("OverviewTab", () => {
	const mockNodeInfo = {
		nodeId: "a".repeat(64),
		nodeAddr: { relayUrl: "https://relay.example.com", addresses: ["1.2.3.4"] },
		activeWatchers: 3,
		whitelistedPeers: 2,
	};

	it("renders metric cards with counts", () => {
		const el = mountOverviewTab({
			shares: [{ id: "s1", name: "share1", capability: "Write" }],
			nodeInfo: null,
			nodeInfoError: null,
			issuedTickets: [
				{ id: "t1", status: "pending" },
				{ id: "t2", status: "revoked" },
			],
			joinedTickets: [{ id: "j1" }],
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
		expect(el.textContent).toContain("Shared Folders");
		expect(el.textContent).toContain("Active Links");
		expect(el.textContent).toContain("Shared with me");
	});

	it("renders node health when nodeInfo is available", () => {
		const el = mountOverviewTab({
			shares: [],
			nodeInfo: mockNodeInfo,
			nodeInfoError: null,
			issuedTickets: [],
			joinedTickets: [],
		});
		expect(el.textContent).toContain("Device Status");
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
		expect(el.textContent).toContain("Fetching device status...");
	});
});
