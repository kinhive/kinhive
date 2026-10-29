// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import type { Share } from "../../api-contracts.mts";
import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { ShareCard } from "../ShareCard.tsrx";

const LONG_SHARE_ID =
	"a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
const LONG_ROOT_PATH =
	"/mnt/nas-volumes/team-shared/projects/2026/very-long-folder-name-that-overflows";

function mountShareCard(
	onViewDetails = vi.fn(),
	share: Share = {
		id: LONG_SHARE_ID,
		name: "Project Files",
		capability: "Write",
		rootPath: LONG_ROOT_PATH,
		createdAt: null,
	},
) {
	const target = document.createElement("div");
	mountComponent(ShareCard, {
		target,
		props: {
			share,
			onViewDetails,
		},
	});
	return target;
}

describe("ShareCard", () => {
	it("orders name with access badge, path, share ID, then actions", () => {
		const el = mountShareCard();
		const text = el.textContent ?? "";
		expect(text).toContain("Project Files");
		expect(text).toContain(t("access.edit"));
		expect(text).toContain(t("folder.invite"));
		expect(text).toContain(t("folder.details"));
		const nameIndex = text.indexOf("Project Files");
		const pathIndex = text.indexOf(LONG_ROOT_PATH);
		const actionsIndex = text.indexOf(t("folder.invite"));
		expect(nameIndex).toBeGreaterThanOrEqual(0);
		expect(pathIndex).toBeGreaterThan(nameIndex);
		expect(actionsIndex).toBeGreaterThan(pathIndex);
	});

	it("wraps the root path inside the card", () => {
		const el = mountShareCard();
		const path = Array.from(el.querySelectorAll("p")).find((node) =>
			node.textContent?.includes(LONG_ROOT_PATH),
		) as HTMLElement;
		expect(path.textContent).toContain(LONG_ROOT_PATH);
		expect(path.className).toContain("wrap-anywhere");
	});

	it("shows the share ID truncated and copies the full ID", () => {
		const el = mountShareCard();
		const code = el.querySelector("code") as HTMLElement;
		expect(code).toBeTruthy();
		expect(code.className).toContain("mono-truncate");
		expect(code.textContent).toContain("...");
		expect(code.textContent).toContain("a1b2c3d4");
		expect(el.textContent).not.toContain(LONG_SHARE_ID);
	});

	it("copies the full share ID from the card", () => {
		const writeText = vi.fn().mockResolvedValue(undefined);
		Object.defineProperty(navigator, "clipboard", {
			value: { writeText },
			configurable: true,
		});
		const el = mountShareCard();
		const copyButton = Array.from(el.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("details.copyId"),
		) as HTMLButtonElement;
		copyButton.click();
		expect(writeText).toHaveBeenCalledWith(LONG_SHARE_ID);
	});

	it("keeps the full share ID off the card", () => {
		const el = mountShareCard();
		expect(el.textContent).not.toContain(LONG_SHARE_ID);
	});

	it("opens folder details from Share", () => {
		const onViewDetails = vi.fn();
		const el = mountShareCard(onViewDetails);
		const shareButton = Array.from(el.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("folder.invite"),
		) as HTMLButtonElement;
		shareButton.click();
		expect(onViewDetails).toHaveBeenCalledTimes(1);
	});

	it("shows conflict badge when conflictCount is provided", () => {
		const target = document.createElement("div");
		mountComponent(ShareCard, {
			target,
			props: {
				share: {
					id: "share-1",
					name: "Conflicted Folder",
					capability: "Write",
					rootPath: "/home/user/project",
					createdAt: null,
				},
				conflictCount: 3,
				onViewDetails: vi.fn(),
			},
		});
		expect(target.textContent).toContain(`3 ${t("conflict.many")}`);
	});

	it("hides conflict badge when conflictCount is zero", () => {
		const target = document.createElement("div");
		mountComponent(ShareCard, {
			target,
			props: {
				share: {
					id: "share-1",
					name: "Clean Folder",
					capability: "Read",
					rootPath: "/home/user/project",
					createdAt: null,
				},
				conflictCount: 0,
				onViewDetails: vi.fn(),
			},
		});
		expect(target.textContent).not.toContain("conflict");
	});
});
