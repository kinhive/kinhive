// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mountComponent } from "../../testUtils/mountComponent.mts";
import { t, tf } from "../../i18n/index.mts";
import { ShareDetails } from "../ShareDetails.tsrx";

const mockApiRestClient = vi.hoisted(() => ({
	listInvites: vi.fn(),
	revokeEntitlement: vi.fn(),
}));

vi.mock("../../api-rest.mts", () => ({
	apiRestClient: mockApiRestClient,
}));

const mockApiDataClient = vi.hoisted(() => ({
	listShares: vi.fn(),
	listSharePeers: vi.fn(),
	getShareSyncProgress: vi.fn(),
	revokeSharePeer: vi.fn(),
	updatePeerGrant: vi.fn(),
	createInvite: vi.fn(),
	removeShare: vi.fn(),
	revokeEntitlement: vi.fn(),
	listShareConflicts: vi.fn(),
	resolveConflict: vi.fn(),
	resolveAllConflicts: vi.fn(),
	listTrustGrants: vi.fn(),
	revokeTrust: vi.fn(),
	grantTrust: vi.fn(),
	getShareSelection: vi.fn(),
	putShareSelection: vi.fn(),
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
					isDirectory: true,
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
		mockApiDataClient.listShareConflicts.mockResolvedValue([]);
		mockApiDataClient.resolveConflict.mockResolvedValue({
			resolved: true,
			message: "resolved",
		});
		mockApiDataClient.resolveAllConflicts.mockResolvedValue({
			resolvedCount: 0,
			failedCount: 0,
			message: "done",
		});
		mockApiDataClient.listTrustGrants.mockResolvedValue([]);
		mockApiDataClient.getShareSelection.mockRejectedValue(
			new Error("API Error: Not Found"),
		);
		mockApiDataClient.putShareSelection.mockResolvedValue({
			selection: {
				shareId: "share-1",
				text: "",
				rules: [],
				excludedPaths: 0,
				selectedPaths: 0,
				manifest: [],
				error: null,
			},
			newlySelected: [],
			newlyDeselected: [],
		});
		mockApiDataClient.createInvite.mockResolvedValue({
			invite: "kinhive1_generated_invite",
			entitlementId: "entitlement-1",
			createdAt: "2024-01-15T10:30:00Z",
			expiresAt: null,
			linkExpiresAt: "2024-01-16T10:30:00Z",
		});
		mockApiRestClient.listInvites.mockResolvedValue([]);
		mockApiRestClient.revokeEntitlement.mockResolvedValue({
			entitlementId: "entitlement-1",
			issuedTicketId: "ticket-1",
			status: "revoked",
			maxUses: 1,
			useCount: 0,
			createdAt: "2024-01-15T10:30:00Z",
		});
		Object.defineProperty(navigator, "clipboard", {
			value: { writeText: vi.fn().mockResolvedValue(undefined) },
			configurable: true,
		});
	});

	it("combines metadata, people, sync, and link controls", async () => {
		const target = mountShareDetails();
		await flushAsync();
		const dialog = target.querySelector("dialog") as HTMLDialogElement;
		const titleId = dialog.getAttribute("aria-labelledby") as string;
		expect(target.querySelector(`#${titleId}`)?.textContent).toBe(
			"Project Files",
		);
		expect(target.textContent).toContain("Project Files");
		expect(target.textContent).toContain(t("nav.people"));
		expect(target.textContent).toContain(t("details.createLink"));
		expect(target.textContent).toContain(t("reuse.single"));
		expect(target.textContent).toContain(t("details.copyLink"));

		const linkLifetimeLabel = Array.from(target.querySelectorAll("label")).find(
			(el) => el.textContent?.includes(t("details.linkLifetime")),
		);
		const linkLifetime = linkLifetimeLabel?.querySelector(
			"select",
		) as HTMLSelectElement | null;
		expect(linkLifetime?.value).toBe(String(7 * 24 * 60 * 60));
		const sevenDayOption = Array.from(linkLifetime?.options ?? []).find(
			(option) => option.value === String(7 * 24 * 60 * 60),
		);
		expect(sevenDayOption?.selected).toBe(true);
		expect(sevenDayOption?.textContent?.trim()).toBe(
			tf("details.linkTtlHours", { count: 168 }),
		);
	});

	it("issues a constrained folder link and copies the full generated token", async () => {
		const onTicketIssued = vi.fn();
		const target = mountShareDetails(onTicketIssued);
		await flushAsync();

		const createButton = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("details.createLinkButton"),
		) as HTMLButtonElement;
		createButton.click();
		await flushAsync();

		expect(mockApiDataClient.createInvite).toHaveBeenCalledWith(
			expect.objectContaining({
				spaceId: "share-1",
				linkTtlSecs: 7 * 24 * 60 * 60,
				constraints: expect.arrayContaining([
					expect.objectContaining({ type: "max_uses", max: 1 }),
					expect.objectContaining({ type: "expires_after" }),
				]),
			}),
		);
		const payload = mockApiDataClient.createInvite.mock.calls[0]?.[0] as {
			expiresAt?: string;
		};
		const oneYearMs = 365 * 24 * 60 * 60 * 1000;
		expect(
			Math.abs(
				new Date(payload.expiresAt as string).getTime() -
					(Date.now() + oneYearMs),
			),
		).toBeLessThan(5 * 60 * 1000);
		expect(onTicketIssued).toHaveBeenCalled();
		expect(
			(target.querySelector("textarea") as HTMLTextAreaElement).value,
		).toBe("kinhive1_generated_invite");

		const copyButton = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("details.copyLink"),
		) as HTMLButtonElement;
		copyButton.click();
		await flushAsync();
		expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
			"kinhive1_generated_invite",
		);
	});

	it("copies the full folder ID", async () => {
		const target = mountShareDetails();
		await flushAsync();
		const idCopyButton = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("details.copyId"),
		) as HTMLButtonElement;
		idCopyButton.click();
		await flushAsync();
		expect(navigator.clipboard.writeText).toHaveBeenCalledWith("share-1");
	});

	it("renders conflicts with type and timestamps and fires per-conflict buttons", async () => {
		const recorded = "2026-10-28T09:30:00Z";
		mockApiDataClient.listShareConflicts.mockResolvedValue([
			{
				shareId: "share-1",
				relativePath: "photos/img.jpg",
				kind: "incoming_shared_path_blocked",
				details: "local file exists",
				createdAt: recorded,
				updatedAt: recorded,
			},
		]);
		const target = mountShareDetails();
		await flushAsync();

		expect(target.textContent).toContain("photos/img.jpg");
		expect(target.textContent).toContain("incoming_shared_path_blocked");
		expect(target.textContent).toContain(new Date(recorded).toLocaleString());

		const clickButton = (label: string) => {
			const button = Array.from(target.querySelectorAll("button")).find(
				(candidate) => candidate.textContent?.trim() === label,
			) as HTMLButtonElement;
			expect(button).toBeTruthy();
			button.click();
		};

		clickButton(t("details.keepLocal"));
		await flushAsync();
		expect(mockApiDataClient.resolveConflict).toHaveBeenLastCalledWith({
			shareId: "share-1",
			relativePath: "photos/img.jpg",
			kind: "incoming_shared_path_blocked",
			strategy: "keep_local",
		});

		clickButton(t("details.keepRemote"));
		await flushAsync();
		expect(mockApiDataClient.resolveConflict).toHaveBeenLastCalledWith({
			shareId: "share-1",
			relativePath: "photos/img.jpg",
			kind: "incoming_shared_path_blocked",
			strategy: "keep_remote",
		});

		clickButton(t("details.keepBoth"));
		await flushAsync();
		expect(mockApiDataClient.resolveConflict).toHaveBeenLastCalledWith({
			shareId: "share-1",
			relativePath: "photos/img.jpg",
			kind: "incoming_shared_path_blocked",
			strategy: "keep_both",
		});

		expect(mockApiDataClient.resolveConflict).toHaveBeenCalledTimes(3);
	});

	it("resolves every conflict through the resolve-all button", async () => {
		const recorded = "2026-10-28T09:30:00Z";
		mockApiDataClient.listShareConflicts.mockResolvedValue([
			{
				shareId: "share-1",
				relativePath: "photos/img.jpg",
				kind: "incoming_shared_path_blocked",
				details: "local file exists",
				createdAt: recorded,
				updatedAt: recorded,
			},
			{
				shareId: "share-1",
				relativePath: "docs/notes.md",
				kind: "file_system_apply_error",
				details: "apply failed",
				createdAt: recorded,
				updatedAt: recorded,
			},
		]);
		const target = mountShareDetails();
		await flushAsync();

		const resolveAll = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("details.resolveAllLocal"),
		) as HTMLButtonElement;
		expect(resolveAll).toBeTruthy();
		resolveAll.click();
		await flushAsync();

		expect(mockApiDataClient.resolveAllConflicts).toHaveBeenCalledWith({
			shareId: "share-1",
			strategy: "keep_local",
		});
	});

	it("omits the access deadline when No term is chosen", async () => {
		const target = mountShareDetails();
		await flushAsync();

		const noTerm = Array.from(target.querySelectorAll("label")).find(
			(label) => label.textContent?.trim() === t("details.noAccessTerm"),
		);
		const checkbox = noTerm?.querySelector(
			"input[type=checkbox]",
		) as HTMLInputElement;
		expect(checkbox).toBeTruthy();
		checkbox.checked = true;
		checkbox.dispatchEvent(new Event("input", { bubbles: true }));
		await flushAsync();

		const createButton = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("details.createLinkButton"),
		) as HTMLButtonElement;
		createButton.click();
		await flushAsync();

		const payload = mockApiDataClient.createInvite.mock.calls[0]?.[0] as {
			expiresAt?: string;
			linkTtlSecs?: number;
			constraints: Array<{ type: string }>;
		};
		expect(payload.linkTtlSecs).toBe(7 * 24 * 60 * 60);
		expect(payload.expiresAt).toBeUndefined();
		expect(
			payload.constraints.some(
				(constraint) => constraint.type === "expires_after",
			),
		).toBe(false);
	});

	it("labels revoking an unclaimed invite as revoking the invite", async () => {
		mockApiRestClient.listInvites.mockResolvedValue([
			{
				entitlementId: "ent-pending",
				status: "pending",
				createdAt: "2024-01-15T10:30:00Z",
				expiresAt: null,
				linkExpiresAt: "2024-01-16T10:30:00Z",
				bound: false,
			},
			{
				entitlementId: "ent-claimed",
				status: "claimed",
				createdAt: "2024-01-15T10:30:00Z",
				expiresAt: null,
				linkExpiresAt: "2024-01-16T10:30:00Z",
				bound: true,
			},
			{
				entitlementId: "ent-expired",
				status: "expired",
				createdAt: "2024-01-15T10:30:00Z",
				expiresAt: null,
				linkExpiresAt: "2024-01-16T10:30:00Z",
				bound: false,
			},
		]);
		const target = mountShareDetails();
		await flushAsync();
		await flushAsync();

		const labels = Array.from(target.querySelectorAll("button")).map((button) =>
			button.textContent?.trim(),
		);
		expect(labels).toContain(t("details.revokeInvite"));
		expect(labels).toContain(t("details.revokeAccess"));
		expect(target.textContent).toContain(t("links.status.off"));

		const revokeInvite = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("details.revokeInvite"),
		) as HTMLButtonElement;
		revokeInvite.click();
		await flushAsync();

		expect(mockApiDataClient.revokeEntitlement).toHaveBeenCalledWith(
			"ent-pending",
		);
	});

	it("offers revoking the access of a bound invite that still allows uses", async () => {
		mockApiRestClient.listInvites.mockResolvedValue([
			{
				entitlementId: "ent-bound",
				status: "pending",
				createdAt: "2024-01-15T10:30:00Z",
				expiresAt: null,
				linkExpiresAt: "2024-01-16T10:30:00Z",
				bound: true,
			},
		]);
		const target = mountShareDetails();
		await flushAsync();
		await flushAsync();

		const labels = Array.from(target.querySelectorAll("button")).map((button) =>
			button.textContent?.trim(),
		);
		expect(labels).toContain(t("details.revokeAccess"));
		expect(labels).not.toContain(t("details.revokeInvite"));
		expect(target.textContent).toContain(
			tf("details.inviteCreated", {
				date: new Date("2024-01-15T10:30:00Z").toLocaleString(),
			}),
		);

		const revokeAccess = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("details.revokeAccess"),
		) as HTMLButtonElement;
		revokeAccess.click();
		await flushAsync();

		expect(mockApiDataClient.revokeEntitlement).toHaveBeenCalledWith(
			"ent-bound",
		);
	});

	// Spec: specs/ui-components.md § "Download Selection" [SELTREE-004, SELTREE-005]
	it("saves the selection and states the plan effect the response reports", async () => {
		mockApiDataClient.listShares.mockResolvedValue([
			{
				id: "share-1",
				name: "Project Files",
				capability: "Read",
				rootPath: "/home/user/project",
				createdAt: null,
			},
		]);
		mockApiDataClient.getShareSelection.mockResolvedValue({
			shareId: "share-1",
			text: "",
			rules: [],
			excludedPaths: 1,
			selectedPaths: 0,
			manifest: [
				{
					relativePath: "photos/a.jpg",
					kind: "available",
					selected: false,
					state: "none",
					rule: null,
					inherited: false,
					sizeBytes: 2048,
				},
			],
			error: null,
		});
		mockApiDataClient.putShareSelection.mockResolvedValue({
			selection: {
				shareId: "share-1",
				text: "+ photos/\n",
				rules: [],
				excludedPaths: 0,
				selectedPaths: 1,
				manifest: [
					{
						relativePath: "photos/a.jpg",
						kind: "available",
						selected: true,
						state: "whole",
						rule: "+photos/",
						inherited: true,
						sizeBytes: 2048,
					},
				],
				error: null,
			},
			newlySelected: ["photos/a.jpg", "photos/b.jpg"],
			newlyDeselected: [],
		});

		const target = mountShareDetails();
		// loadShare awaits the selection fetch, so the pane appears a tick later
		// than the rest of the dialog.
		for (let i = 0; i < 8; i += 1) await flushAsync();

		// Both panes render; the publish side is disabled with its reason.
		expect(
			target.querySelector('[data-testid="SelectionDownloadPane"]'),
		).not.toBeNull();
		const publish = target.querySelector(
			'[data-testid="SelectionPublishPane"]',
		);
		expect(publish?.getAttribute("aria-disabled")).toBe("true");
		expect(publish?.textContent).toContain(t("selection.publish.disabled"));

		const save = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("selection.save"),
		) as HTMLButtonElement;
		save.click();
		await flushAsync();

		expect(mockApiDataClient.putShareSelection).toHaveBeenCalledWith(
			"share-1",
			{ text: "" },
		);
		const notice = target.querySelector('[data-testid="SelectionSavedNotice"]');
		expect(notice?.textContent).toContain(
			tf("selection.saved", { selected: 2, deselected: 0 }),
		);
		expect(notice?.textContent).toContain(
			tf("selection.savedPaths", {
				paths: "photos/a.jpg, photos/b.jpg",
			}),
		);
	});
});
