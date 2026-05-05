// Spec: specs/ticket-lifecycle.md § "Ticket Issue / Revoke"
// @vitest-environment happy-dom
import { mount } from "ripple";
import { describe, expect, it, vi } from "vitest";

import { TicketsTab } from "../TicketsTab.tsrx";

function mountTicketsTab(props: {
	issuedTickets: {
		id: string;
		mode: string;
		status: string;
		shareId: string;
		constraintsLabel: string;
		useCount: number;
		ticket: string;
	}[];
	joinedTickets: {
		id: string;
		shareId: string;
		rootPath: string | null;
		joinedAt: string;
	}[];
	ticketsError: string | null;
	onRevokeTicket: (id: string) => void;
	shares: { id: string; name?: string; rootPath?: string }[];
}) {
	const target = document.createElement("div");
	mount(TicketsTab, { target, props });
	return target;
}

describe("TicketsTab", () => {
	const mockIssued = [
		{
			id: "t1",
			mode: "Read",
			status: "pending",
			shareId: "share1",
			constraintsLabel: "max 5 uses",
			useCount: 2,
			ticket: "docabc123",
		},
		{
			id: "t2",
			mode: "Write",
			status: "revoked",
			shareId: "share2",
			constraintsLabel: "unlimited",
			useCount: 0,
			ticket: "docdef456",
		},
	];

	const mockShares = [
		{ id: "share1", name: "My Folder" },
		{ id: "share2", name: "Work Folder" },
	];

	const mockJoined = [
		{
			id: "j1",
			shareId: "a".repeat(64),
			rootPath: "/home/user/shared",
			joinedAt: "2024-01-15T10:30:00Z",
		},
	];

	it("renders issued tickets heading", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			joinedTickets: [],
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain("Active Links");
	});

	it("renders joined tickets heading", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			joinedTickets: [],
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain("Shared with me");
	});

	it("shows empty messages when no tickets", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			joinedTickets: [],
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain("No active links yet.");
		expect(el.textContent).toContain("Nothing shared with you yet.");
	});

	it("shows error message", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			joinedTickets: [],
			ticketsError: "Failed to fetch tickets",
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain("Failed to fetch tickets");
	});

	it("renders issued ticket details", () => {
		const el = mountTicketsTab({
			issuedTickets: mockIssued,
			joinedTickets: [],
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
			joinedTickets: [],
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
			joinedTickets: [],
			ticketsError: null,
			onRevokeTicket: onRevoke,
			shares: mockShares,
		});
		const revokeBtn = el.querySelector("button") as HTMLButtonElement;
		revokeBtn.click();
		expect(onRevoke).toHaveBeenCalledWith("t1");
	});

	it("renders joined ticket details", () => {
		const el = mountTicketsTab({
			issuedTickets: [],
			joinedTickets: mockJoined,
			ticketsError: null,
			onRevokeTicket: vi.fn(),
			shares: [],
		});
		expect(el.textContent).toContain("Share " + "a".repeat(64));
		expect(el.textContent).toContain("Destination: /home/user/shared");
	});
});
