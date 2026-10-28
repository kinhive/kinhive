// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { ShareCard } from "../ShareCard.tsrx";

function mountShareCard(onViewDetails = vi.fn()) {
	const target = document.createElement("div");
	mountComponent(ShareCard, {
		target,
		props: {
			share: {
				id: "share-1",
				name: "Project Files",
				capability: "Write",
				rootPath: "/home/user/project",
				createdAt: null,
			},
			onViewDetails,
		},
	});
	return target;
}

describe("ShareCard", () => {
	it("orders name with access badge, path, then actions", () => {
		const el = mountShareCard();
		const text = el.textContent ?? "";
		expect(text).toContain("Project Files");
		expect(text).toContain(t("access.edit"));
		expect(text).toContain(t("folder.invite"));
		expect(text).toContain(t("folder.details"));
		const nameIndex = text.indexOf("Project Files");
		const pathIndex = text.indexOf("/home/user/project");
		const actionsIndex = text.indexOf(t("folder.invite"));
		expect(nameIndex).toBeGreaterThanOrEqual(0);
		expect(pathIndex).toBeGreaterThan(nameIndex);
		expect(actionsIndex).toBeGreaterThan(pathIndex);
	});

	it("keeps the full share ID off the card", () => {
		const el = mountShareCard();
		expect(el.textContent).not.toContain("share-1");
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
