// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mountComponent } from "../../testUtils/mountComponent.mts";
import { ShareDetails } from "../ShareDetails.tsrx";

const mockApiDataClient = vi.hoisted(() => ({
	listShares: vi.fn(),
	listSharePeers: vi.fn(),
	getShareSyncProgress: vi.fn(),
	revokeSharePeer: vi.fn(),
	updatePeerGrant: vi.fn(),
	issueShareTicket: vi.fn(),
	removeShare: vi.fn(),
}));

vi.mock("../../api-data.mts", () => ({
	apiDataClient: mockApiDataClient,
}));

vi.mock("../../utils/polling.mts", () => ({
	startPolling: vi.fn(() => () => {}),
}));

async function flushAsync() {
	await Promise.resolve();
	await Promise.resolve();
	flushSync();
}

function mountShareDetails(onTicketIssued = vi.fn()) {
	const target = document.createElement("div");
	mountComponent(ShareDetails, {
		target,
		props: {
			shareId: "share-1",
			mounts: [
				{
					source: "/dev/sda1",
					target: "/home/user",
					fsType: "ext4",
					isReadOnly: false,
				},
			],
			onClose: vi.fn(),
			onTicketIssued,
		},
	});
	return target;
}

describe("ShareDetails", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		mockApiDataClient.listShares.mockResolvedValue([
			{
				id: "share-1",
				name: "Project Files",
				capability: "Write",
				rootPath: "/home/user/project",
				createdAt: null,
			},
		]);
		mockApiDataClient.listSharePeers.mockResolvedValue([]);
		mockApiDataClient.getShareSyncProgress.mockResolvedValue(null);
		mockApiDataClient.issueShareTicket.mockResolvedValue({
			id: "ticket-1",
			ticket: "generated-token",
			entitlements: [
				{
					entitlementId: "entitlement-1",
					ticket: "generated-token#entitlement-1",
				},
			],
			constraints: [],
			constraintsLabel: "single use",
			createdAt: "2024-01-15T10:30:00Z",
			expiresAt: null,
			status: "pending",
			useCount: 0,
		});
		Object.defineProperty(navigator, "clipboard", {
			value: { writeText: vi.fn().mockResolvedValue(undefined) },
			configurable: true,
		});
	});

	it("combines metadata, people, sync, and link controls", async () => {
		const target = mountShareDetails();
		await flushAsync();
		expect(target.textContent).toContain("Folder sharing");
		expect(target.textContent).toContain("Project Files");
		expect(target.textContent).toContain("People with access");
		expect(target.textContent).toContain("Create invite link");
		expect(target.textContent).toContain("Single-use");
		expect(target.textContent).toContain("Copy link");
	});

	it("issues a constrained folder link and copies the full generated token", async () => {
		const onTicketIssued = vi.fn();
		const target = mountShareDetails(onTicketIssued);
		await flushAsync();

		const createButton = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === "Create link",
		) as HTMLButtonElement;
		createButton.click();
		await flushAsync();

		expect(mockApiDataClient.issueShareTicket).toHaveBeenCalledWith(
			expect.objectContaining({
				docId: "share-1",
				mode: "Read",
				constraints: expect.arrayContaining([
					expect.objectContaining({ type: "max_uses", max: 1 }),
					expect.objectContaining({ type: "expires_after" }),
				]),
			}),
		);
		expect(onTicketIssued).toHaveBeenCalled();
		expect(
			(target.querySelector("textarea") as HTMLTextAreaElement).value,
		).toBe("generated-token#entitlement-1");

		const copyButton = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === "Copy link",
		) as HTMLButtonElement;
		copyButton.click();
		await flushAsync();
		expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
			"generated-token#entitlement-1",
		);
	});
});
