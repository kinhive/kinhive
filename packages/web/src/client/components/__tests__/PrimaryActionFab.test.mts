// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { PrimaryActionFab } from "../PrimaryActionFab.tsrx";

function mountFab(props?: {
	onShare?: () => void;
	onJoin?: () => void;
	actionsDisabled?: boolean;
}) {
	const target = document.createElement("div");
	document.body.append(target);
	const cleanup = mountComponent(PrimaryActionFab, {
		target,
		props: {
			onShare: props?.onShare ?? vi.fn(),
			onJoin: props?.onJoin ?? vi.fn(),
			actionsDisabled: props?.actionsDisabled ?? false,
		},
	});
	flushSync();
	return { target, cleanup };
}

function click(el: Element) {
	flushSync(() => {
		el.dispatchEvent(new MouseEvent("click", { bubbles: true }));
	});
}

function pressEscape() {
	flushSync(() => {
		window.dispatchEvent(
			new KeyboardEvent("keydown", {
				key: "Escape",
				bubbles: true,
				cancelable: true,
			}),
		);
	});
}

function fabButton(target: HTMLElement): HTMLButtonElement {
	const button = Array.from(target.querySelectorAll("button")).find(
		(el) => el.textContent?.trim() === t("action.add"),
	);
	if (!(button instanceof HTMLButtonElement)) {
		throw new Error("no add entry point");
	}
	return button;
}

function sheetButton(target: HTMLElement, label: string): HTMLButtonElement {
	const button = Array.from(target.querySelectorAll("button")).find(
		(el) => el.textContent?.trim() === label,
	);
	if (!(button instanceof HTMLButtonElement)) {
		throw new Error(`no sheet action ${label}`);
	}
	return button;
}

describe("PrimaryActionFab", () => {
	// Spec: specs/ui-components.md § "Primary Action Entry Point" [PRIMACT-001]
	it("starts closed with both primary actions hidden", () => {
		const { target } = mountFab();
		const fab = fabButton(target);
		expect(fab.getAttribute("aria-expanded")).toBe("false");
		expect(target.textContent).not.toContain(t("action.shareFolder"));
		expect(target.textContent).not.toContain(t("action.addFromLink"));
	});

	// Spec: specs/ui-components.md § "Primary Action Entry Point" [PRIMACT-001]
	it("opens the sheet with the two primary actions", () => {
		const { target } = mountFab();
		click(fabButton(target));
		expect(fabButton(target).getAttribute("aria-expanded")).toBe("true");
		expect(sheetButton(target, t("action.shareFolder"))).toBeTruthy();
		expect(sheetButton(target, t("action.addFromLink"))).toBeTruthy();
	});

	// Spec: specs/ui-components.md § "Primary Action Entry Point" [PRIMACT-002]
	it("launches the chosen action and returns focus to the add entry point", () => {
		const onShare = vi.fn();
		const { target } = mountFab({ onShare });
		const fab = fabButton(target);
		click(fab);
		click(sheetButton(target, t("action.shareFolder")));
		expect(onShare).toHaveBeenCalledTimes(1);
		expect(fab.getAttribute("aria-expanded")).toBe("false");
		expect(document.activeElement).toBe(fab);
	});

	// Spec: specs/ui-components.md § "Primary Action Entry Point" [PRIMACT-002]
	it("closes the sheet on Escape and keeps focus on the add entry point", () => {
		const { target } = mountFab();
		const fab = fabButton(target);
		click(fab);
		pressEscape();
		expect(fab.getAttribute("aria-expanded")).toBe("false");
		expect(document.activeElement).toBe(fab);
	});

	// Spec: specs/ui-components.md § "Primary Action Entry Point" [PRIMACT-003]
	it("renders the sheet actions disabled while the shell is still checking", () => {
		const { target } = mountFab({ actionsDisabled: true });
		click(fabButton(target));
		expect(sheetButton(target, t("action.shareFolder")).disabled).toBe(true);
		expect(sheetButton(target, t("action.addFromLink")).disabled).toBe(true);
	});
});
