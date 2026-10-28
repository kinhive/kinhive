// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import { mountComponent } from "../../testUtils/mountComponent.mts";
import { NAV_ITEMS } from "../../navigation.mts";
import type { WorkspaceTab } from "../../types.mts";
import { AppNav } from "../AppNav.tsrx";

function mountAppNav(props?: {
	active?: WorkspaceTab;
	isOpen?: boolean;
	onSelect?: (tab: WorkspaceTab) => void;
	onClose?: () => void;
}) {
	const target = document.createElement("div");
	document.body.append(target);
	const cleanup = mountComponent(AppNav, {
		target,
		props: {
			items: NAV_ITEMS,
			active: props?.active ?? "status",
			isOpen: props?.isOpen ?? false,
			onSelect: props?.onSelect ?? vi.fn(),
			onClose: props?.onClose ?? vi.fn(),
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

function navButton(target: HTMLElement, tab: WorkspaceTab): HTMLButtonElement {
	const label = NAV_ITEMS.find((item) => item.id === tab)?.label;
	const button = Array.from(target.querySelectorAll("button.nav-item")).find(
		(el) => el.textContent?.trim() === label,
	);
	if (!(button instanceof HTMLButtonElement)) {
		throw new Error(`no nav button for ${tab}`);
	}
	return button;
}

describe("AppNav", () => {
	// Spec: specs/ui-components.md § "Header and Navigation Source" [UISHELL-005]
	it("renders one button per shared navigation item", () => {
		const { target } = mountAppNav();
		const labels = Array.from(target.querySelectorAll("button.nav-item")).map(
			(el) => el.textContent?.trim(),
		);
		expect(labels).toHaveLength(NAV_ITEMS.length);
		expect(new Set(labels)).toEqual(
			new Set(NAV_ITEMS.map((item) => item.label)),
		);
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-007]
	it("sets aria-current on exactly one item", () => {
		const { target } = mountAppNav({ active: "links" });
		expect(target.querySelectorAll("[aria-current]")).toHaveLength(1);
		const current = target.querySelectorAll('[aria-current="page"]');
		expect(current).toHaveLength(1);
		expect(current[0]?.textContent?.trim()).toBe(
			NAV_ITEMS.find((item) => item.id === "links")?.label,
		);
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-003]
	it("focuses the current item when the drawer is open", () => {
		const { target } = mountAppNav({ active: "people", isOpen: true });
		expect(document.activeElement).toBe(navButton(target, "people"));
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-004]
	it("closes on Escape while open", () => {
		const onClose = vi.fn();
		mountAppNav({ isOpen: true, onClose });
		pressEscape();
		expect(onClose).toHaveBeenCalledTimes(1);
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-004]
	it("does not handle Escape while closed", () => {
		const onClose = vi.fn();
		mountAppNav({ isOpen: false, onClose });
		pressEscape();
		expect(onClose).not.toHaveBeenCalled();
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-005]
	it("closes when the scrim is clicked", () => {
		const onClose = vi.fn();
		const { target } = mountAppNav({ isOpen: true, onClose });
		const scrim = target.querySelector(".nav-scrim");
		expect(scrim).not.toBeNull();
		click(scrim as Element);
		expect(onClose).toHaveBeenCalledTimes(1);
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-006]
	it("selects a tab and closes the drawer when an item is clicked", () => {
		const onSelect = vi.fn();
		const onClose = vi.fn();
		const { target } = mountAppNav({ isOpen: true, onSelect, onClose });
		click(navButton(target, "storage"));
		expect(onSelect).toHaveBeenCalledWith("storage");
		expect(onClose).toHaveBeenCalledTimes(1);
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-006]
	it("selects a tab without closing while the drawer is closed", () => {
		const onSelect = vi.fn();
		const onClose = vi.fn();
		const { target } = mountAppNav({ isOpen: false, onSelect, onClose });
		click(navButton(target, "folders"));
		expect(onSelect).toHaveBeenCalledWith("folders");
		expect(onClose).not.toHaveBeenCalled();
	});
});
