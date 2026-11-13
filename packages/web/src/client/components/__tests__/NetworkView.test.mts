// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import type {
	ActivityEvent,
	JoinedTicket,
	Share,
	SharePeer,
	SyncProgress,
} from "../../api-contracts.mts";
import { t, tf } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { NetworkView } from "../NetworkView.tsrx";

function share(id: string, name = id): Share {
	return { id, name, capability: "Write", createdAt: null, rootPath: null };
}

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

function joined(shareId: string): JoinedTicket {
	return {
		id: `j-${shareId}`,
		shareId,
		ticket: "kinhive1_x",
		joinedAt: "2026-11-13T09:00:00Z",
		rootPath: "/mirror",
		issuedTicketId: null,
	};
}

function mount(props: {
	shares?: Share[];
	joinedTickets?: JoinedTicket[];
	activity?: ActivityEvent[];
	peersByShare?: Record<string, SharePeer[]>;
	progressByShare?: Record<string, SyncProgress | null>;
	onOpenFolder?: (shareId: string) => void;
}) {
	const target = document.createElement("div");
	mountComponent(NetworkView, {
		target,
		props: {
			shares: props.shares ?? [],
			joinedTickets: props.joinedTickets ?? [],
			activity: props.activity ?? [],
			peersByShare: props.peersByShare ?? {},
			progressByShare: props.progressByShare ?? {},
			onOpenFolder: props.onOpenFolder ?? vi.fn(),
		},
	});
	flushSync();
	return target;
}

// Spec: specs/ui-components.md § "Network View" [NETVIEW-001, NETVIEW-003]
describe("NetworkView", () => {
	it("renders a real table with the six columns and no throughput column", () => {
		const el = mount({ shares: [share("s1", "Docs")] });
		const table = el.querySelector("table");
		expect(table).not.toBeNull();
		const headers = [...el.querySelectorAll("thead th")].map((th) =>
			th.textContent?.trim(),
		);
		expect(headers).toContain(t("network.folder"));
		expect(headers).toContain(t("network.role"));
		expect(headers).toContain(t("network.devices"));
		expect(headers).toContain(t("network.direction"));
		expect(headers).toContain(t("network.sync"));
		expect(headers).toContain(t("network.lastActivity"));
		// No byte, rate or size column: the API carries no counters.
		const joinedHeaders = headers.join(" ").toLowerCase();
		for (const banned of ["bajt", "byte", "mb/s", "rate", "prędkość"]) {
			expect(joinedHeaders).not.toContain(banned);
		}
	});

	it("uses a row header per folder so the table is navigable", () => {
		const el = mount({ shares: [share("s1", "Docs")] });
		const rowHeader = el.querySelector("tbody th[scope='row']");
		expect(rowHeader?.textContent).toContain("Docs");
	});

	it("renders a list for the mobile layout with the same fields", () => {
		const el = mount({ shares: [share("s1", "Docs")] });
		const list = el.querySelector('[data-testid="NetworkList"]');
		expect(list).not.toBeNull();
		expect(list?.textContent).toContain("Docs");
		expect(list?.textContent).toContain(t("network.role.owner"));
	});

	it("derives the role from the joined-invite list", () => {
		const el = mount({
			shares: [share("owned", "Mine"), share("joined", "Theirs")],
			joinedTickets: [joined("joined")],
		});
		const rows = [...el.querySelectorAll("tbody tr")].filter((row) =>
			row.querySelector("th[scope='row']"),
		);
		expect(rows[0].textContent).toContain(t("network.role.owner"));
		expect(rows[1].textContent).toContain(t("network.role.joined"));
	});

	it("shows the device count, direction and sync state per folder", () => {
		const el = mount({
			shares: [share("s1", "Docs")],
			peersByShare: {
				s1: [
					peer({ peerId: "a" }),
					peer({ peerId: "b", connectionPath: "relay" }),
				],
			},
			progressByShare: {
				s1: {
					shareId: "s1",
					phase: "applying-plan",
					processedItems: 1,
					totalItems: 2,
					message: "",
					isError: false,
					updatedAt: "2026-11-13T10:00:00Z",
				},
			},
		});
		expect(el.textContent).toContain(tf("swarm.devices", { count: 2 }));
		expect(el.textContent).toContain(t("dir.upload"));
		expect(el.textContent).toContain(t("sync.syncing"));
	});

	it("shows the latest activity timestamp per folder", () => {
		const el = mount({
			shares: [share("s1", "Docs")],
			activity: [
				{
					id: "e1",
					kind: "share_created",
					message: "created",
					createdAt: "2026-11-13T09:00:00Z",
					shareId: "s1",
				},
				{
					id: "e2",
					kind: "ticket_issued",
					message: "issued",
					createdAt: "2026-11-13T11:00:00Z",
					shareId: "s1",
				},
			],
		});
		expect(el.textContent).toContain(
			new Date("2026-11-13T11:00:00Z").toLocaleString(),
		);
	});

	it("says so when a folder has no activity", () => {
		const el = mount({ shares: [share("s1", "Docs")] });
		expect(el.textContent).toContain(t("network.noActivity"));
	});

	it("shows the empty state when there are no folders", () => {
		const el = mount({ shares: [] });
		expect(el.textContent).toContain(t("network.empty"));
	});
});

// Spec: specs/ui-components.md § "Network View" [NETVIEW-002]
describe("NetworkView expanders", () => {
	it("starts collapsed with aria-expanded=false", () => {
		const el = mount({ shares: [share("s1", "Docs")] });
		const buttons = [...el.querySelectorAll("button[aria-expanded]")];
		expect(buttons.length).toBeGreaterThan(0);
		for (const button of buttons) {
			expect(button.getAttribute("aria-expanded")).toBe("false");
		}
	});

	it("expands a row into the sync status and the device list", () => {
		const el = mount({
			shares: [share("s1", "Docs")],
			peersByShare: { s1: [peer()] },
		});
		const button = el.querySelector(
			"table button[aria-expanded]",
		) as HTMLButtonElement;
		flushSync(() => button.click());
		expect(button.getAttribute("aria-expanded")).toBe("true");
		const details = el.querySelector("#network-details-s1");
		expect(details).not.toBeNull();
		expect(details?.textContent).toContain(t("sync.waiting"));
		expect(details?.textContent).toContain(t("peers.person"));
	});

	it("points aria-controls at the region it expands", () => {
		const el = mount({ shares: [share("s1", "Docs")] });
		const button = el.querySelector(
			"table button[aria-expanded]",
		) as HTMLButtonElement;
		expect(button.getAttribute("aria-controls")).toBe("network-details-s1");
	});

	it("offers no revoke control in the read-only device list", () => {
		const el = mount({
			shares: [share("s1", "Docs")],
			peersByShare: { s1: [peer()] },
		});
		flushSync(() =>
			(
				el.querySelector("table button[aria-expanded]") as HTMLButtonElement
			).click(),
		);
		const details = el.querySelector("#network-details-s1");
		const revoke = [...(details?.querySelectorAll("button") ?? [])].find(
			(button) => button.textContent?.trim() === t("people.revoke"),
		);
		expect(revoke).toBeUndefined();
	});

	it("opens the folder details from an expanded row", () => {
		const onOpenFolder = vi.fn();
		const el = mount({ shares: [share("s1", "Docs")], onOpenFolder });
		flushSync(() =>
			(
				el.querySelector("table button[aria-expanded]") as HTMLButtonElement
			).click(),
		);
		const detailsButton = [...el.querySelectorAll("button")].find(
			(button) => button.textContent?.trim() === t("folder.details"),
		) as HTMLButtonElement;
		flushSync(() => detailsButton.click());
		expect(onOpenFolder).toHaveBeenCalledWith("s1");
	});
});
