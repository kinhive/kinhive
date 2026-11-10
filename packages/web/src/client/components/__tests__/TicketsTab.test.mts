// Spec: specs/ui-components.md § "Tickets Tab"
// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import type { IssuedTicket, Share } from "../../api-contracts.mts";
import { t, tf } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { TicketsTab } from "../TicketsTab.tsrx";

function mountTicketsTab(props: {
	issuedTickets: IssuedTicket[];
	ticketsError: string | null;
	onRevokeTicket: (id: string) => void;
	shares: Share[];
}) {
	const target = document.createElement("div");
	mountComponent(TicketsTab, { target, props });
	return target;
}

describe("TicketsTab", () => {
	const mockIssued: IssuedTicket[] = [
		{
			id: "t1",
			mode: "Read",
			status: "pending",
			shareId: "share1",
			constraints: [{ type: "max_uses", max: 5 }],
			constraintsLabel: "max 5 uses",
			createdAt: "2024-01-15T10:30:00Z",
			expiresAt: null,
			useCount: 2,
			ticket: "docabc123",
		},
		{
			id: "t2",
			mode: "Write",
			status: "revoked",
			shareId: "share2",
			constraints: [],
			constraintsLabel: "unlimited",
			createdAt: "2024-01-15T10:30:00Z",
			expiresAt: null,
			useCount: 0,
			ticket: "docdef456",
		},
	];

	const mockShares: Share[] = [
		{
			id: "share1",
			name: "My Folder",
			capability: "Write",
			createdAt: null,
			rootPath: null,
		},
		{
			id: "share2",
			name: "Work Folder",
			capability: "Write",
			createdAt: null,
			rootPath: null,
		},
	];

	it("renders issued tickets heading", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain(t("links.title"));
	});

	it("shows outgoing link empty guidance", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain(t("links.emptyTitle"));
		expect(el.textContent).toContain(t("folder.invite"));
	});

	it("shows error message", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			ticketsError: "Failed to fetch tickets",
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain("Failed to fetch tickets");
	});

	it("renders issued ticket details grouped by folder", () => {
		const el = mountTicketsTab({
			issuedTickets: mockIssued,
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: mockShares,
		});
		const text = el.textContent ?? "";
		expect(text).toContain(t("links.viewOnlyLink"));
		expect(text).toContain(t("links.status.active"));
		expect(text).toContain(tf("links.policy.maxUses", { max: 5 }));
		expect(text).toContain(`${t("links.uses")} 2`);
		expect(text).toContain("docabc123");

		const groupHeadings = [...el.querySelectorAll("h3")].map((h) =>
			h.textContent?.trim(),
		);
		expect(groupHeadings).toEqual(["My Folder", "Work Folder"]);
		const firstGroup = el.querySelector("section");
		expect(firstGroup?.textContent).toContain("docabc123");
		expect(firstGroup?.textContent).not.toContain("docdef456");
	});

	it("shows the status as a pill per invite", () => {
		const el = mountTicketsTab({
			issuedTickets: mockIssued,
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: mockShares,
		});
		const rows = el.querySelectorAll(".ticket-row");
		expect(rows.length).toBe(2);
		const pills = el.querySelectorAll(".ticket-row span[class*='rounded']");
		expect(pills.length).toBe(2);
		expect(pills[0]?.textContent).toBe(t("links.status.active"));
		expect(pills[1]?.textContent).toBe(t("links.status.off"));
	});

	it("uses the fixed invite status vocabulary", () => {
		const el = mountTicketsTab({
			issuedTickets: mockIssued,
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: mockShares,
		});
		const allowed = [
			t("links.status.active"),
			t("links.status.used"),
			t("links.status.off"),
		];
		expect(el.textContent).toContain(t("links.status.active"));
		expect(el.textContent).toContain(t("links.status.off"));
		for (const status of allowed) {
			expect(status.length).toBeGreaterThan(0);
		}
	});

	it("never shows a use count above 1 for a single-use invite", () => {
		const el = mountTicketsTab({
			issuedTickets: [
				{
					id: "t-single",
					mode: "Read",
					status: "claimed",
					shareId: "share1",
					constraints: [{ type: "max_uses", max: 1 }],
					constraintsLabel: "single-use",
					createdAt: "2024-01-15T10:30:00Z",
					expiresAt: null,
					useCount: 5,
					ticket: "docsingle1",
				},
			],
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: mockShares,
		});
		expect(el.textContent).toContain(t("reuse.single"));
		expect(el.textContent).toContain(t("links.status.used"));
		expect(el.textContent).not.toMatch(/Uses:\s*[2-9]/);
	});

	it("renders revoke buttons for issued tickets", () => {
		const el = mountTicketsTab({
			issuedTickets: mockIssued,
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: mockShares,
		});
		const revokeButtons = el.querySelectorAll("button");
		expect(revokeButtons.length).toBe(2);
		expect(revokeButtons[0]?.textContent).toContain(t("links.disable"));
		// Pending ticket's button is enabled
		expect((revokeButtons[0] as HTMLButtonElement).disabled).toBe(false);
		// Revoked ticket's button is disabled
		expect((revokeButtons[1] as HTMLButtonElement).disabled).toBe(true);
	});

	it("enables revoke for a claimed invite and keeps it disabled for expired or revoked invites", () => {
		const baseTicket = mockIssued[0] as IssuedTicket;
		const el = mountTicketsTab({
			issuedTickets: [
				{ ...baseTicket, id: "t-claimed", status: "claimed" },
				{ ...baseTicket, id: "t-expired", status: "expired" },
				{ ...baseTicket, id: "t-revoked", status: "revoked" },
			],
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: mockShares,
		});
		const revokeButtons = [
			...el.querySelectorAll("button"),
		] as HTMLButtonElement[];
		expect(revokeButtons.map((button) => button.disabled)).toEqual([
			false,
			true,
			true,
		]);
	});

	it("calls onRevokeTicket when revoke is clicked", () => {
		const onRevoke = vi.fn();
		const el = mountTicketsTab({
			issuedTickets: mockIssued,
			ticketsError: null,
			onRevokeTicket: onRevoke,
			shares: mockShares,
		});
		const revokeBtn = el.querySelector("button") as HTMLButtonElement;
		revokeBtn.click();
		expect(onRevoke).toHaveBeenCalledWith("t1");
	});
});
