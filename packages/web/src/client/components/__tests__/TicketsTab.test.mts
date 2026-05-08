// Spec: specs/ticket-lifecycle.md § "Ticket Issue / Revoke"
// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import type { IssuedTicket, Share } from "../../api-contracts.mts";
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
			constraints: [],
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
		expect(el.textContent).toContain("Active Links");
	});

	it("shows outgoing link empty guidance", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain("No active outgoing links");
		expect(el.textContent).toContain("Open a folder and choose Share");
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

	it("renders issued ticket details", () => {
		const el = mountTicketsTab({
			issuedTickets: mockIssued,
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: mockShares,
		});
		expect(el.textContent).toContain("View-only link · active · max 5 uses");
		expect(el.textContent).toContain("Folder: My Folder");
		expect(el.textContent).toContain("Uses: 2");
		expect(el.textContent).toContain("docabc123");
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
		// Pending ticket's button is enabled
		expect((revokeButtons[0] as HTMLButtonElement).disabled).toBe(false);
		// Revoked ticket's button is disabled
		expect((revokeButtons[1] as HTMLButtonElement).disabled).toBe(true);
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
