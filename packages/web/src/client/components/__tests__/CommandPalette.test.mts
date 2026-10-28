// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import { mountComponent } from "../../testUtils/mountComponent.mts";
import { CommandPalette } from "../CommandPalette.tsrx";

function mountCommandPalette(props?: {
	onNavigate?: (tab: string) => void;
	onOpenCreate?: () => void;
	onOpenJoin?: () => void;
}) {
	const target = document.createElement("div");
	const cleanup = mountComponent(CommandPalette, {
		target,
		props: {
			onNavigate: props?.onNavigate ?? vi.fn(),
			onOpenCreate: props?.onOpenCreate ?? vi.fn(),
			onOpenJoin: props?.onOpenJoin ?? vi.fn(),
		},
	});
	return { target, cleanup };
}

function triggerCommandPalette() {
	flushSync(() => {
		window.dispatchEvent(
			new KeyboardEvent("keydown", {
				key: "k",
				ctrlKey: true,
				bubbles: true,
			}),
		);
	});
}

/** Flush Ripple's batched DOM updates */
function flush(fn?: () => void) {
	flushSync(fn);
}

// Spec: specs/ui-components.md § "Command Palette"
describe("CommandPalette", () => {
	it("is initially hidden", () => {
		const { target } = mountCommandPalette();
		expect(target.querySelector("input")).toBeNull();
	});

	it("opens on Ctrl+K", () => {
		const { target } = mountCommandPalette();
		triggerCommandPalette();
		flush();
		expect(target.querySelector("input")).not.toBeNull();
	});

	it("shows all command actions when open", () => {
		const { target } = mountCommandPalette();
		triggerCommandPalette();
		flush();
		expect(target.textContent).toContain("Go to Status");
		expect(target.textContent).toContain("Go to Folders");
		expect(target.textContent).toContain("Go to Links");
		expect(target.textContent).toContain("Go to Shared with me");
		expect(target.textContent).toContain("Go to People");
		expect(target.textContent).toContain("Go to Storage");
		expect(target.textContent).toContain("Share a Folder");
		expect(target.textContent).toContain("Join Shared Folder");
	});

	it("navigates to Shared with me from the command palette", () => {
		const onNavigate = vi.fn();
		const { target } = mountCommandPalette({ onNavigate });
		triggerCommandPalette();
		flush();
		const buttons = target.querySelectorAll("button.action-row");
		const btn = Array.from(buttons).find(
			(b) => b.textContent?.trim() === "Go to Shared with me",
		) as HTMLButtonElement;
		btn.click();
		expect(onNavigate).toHaveBeenCalledWith("shared");
	});

	it("closes on Ctrl+K again", () => {
		const { target } = mountCommandPalette();
		triggerCommandPalette();
		flush();
		expect(target.querySelector("input")).not.toBeNull();
		triggerCommandPalette();
		flush();
		expect(target.querySelector("input")).toBeNull();
	});

	it("filters commands by input text", () => {
		const { target } = mountCommandPalette();
		triggerCommandPalette();
		flush();
		const input = target.querySelector("input") as HTMLInputElement;
		input.value = "Folder";
		flushSync(() => {
			input.dispatchEvent(new Event("input", { bubbles: true }));
		});
		flush();

		const buttons = target.querySelectorAll("button.action-row");
		const labels = Array.from(buttons).map((b) => b.textContent?.trim());
		expect(labels).toContain("Go to Folders");
		expect(labels).toContain("Share a Folder");
		expect(labels).not.toContain("Go to People");
	});

	it("calls onNavigate when a navigation command is run", () => {
		const onNavigate = vi.fn();
		const { target } = mountCommandPalette({ onNavigate });
		triggerCommandPalette();
		flush();
		const buttons = target.querySelectorAll("button.action-row");
		const sharesBtn = Array.from(buttons).find(
			(b) => b.textContent?.trim() === "Go to Folders",
		) as HTMLButtonElement;
		sharesBtn.click();
		expect(onNavigate).toHaveBeenCalledWith("folders");
	});

	it("closes palette after running a command", () => {
		const { target } = mountCommandPalette();
		triggerCommandPalette();
		flush();
		const buttons = target.querySelectorAll("button.action-row");
		(buttons[0] as HTMLButtonElement).click();
		flush();
		expect(target.querySelector("input")).toBeNull();
	});

	it("calls onOpenCreate when Share a Folder command is run", () => {
		const onOpenCreate = vi.fn();
		const { target } = mountCommandPalette({ onOpenCreate });
		triggerCommandPalette();
		flush();
		const buttons = target.querySelectorAll("button.action-row");
		const btn = Array.from(buttons).find(
			(b) => b.textContent?.trim() === "Share a Folder",
		) as HTMLButtonElement;
		btn.click();
		expect(onOpenCreate).toHaveBeenCalled();
	});

	it("calls onOpenJoin when Join Shared Folder command is run", () => {
		const onOpenJoin = vi.fn();
		const { target } = mountCommandPalette({ onOpenJoin });
		triggerCommandPalette();
		flush();
		const buttons = target.querySelectorAll("button.action-row");
		const btn = Array.from(buttons).find(
			(b) => b.textContent?.trim() === "Join Shared Folder",
		) as HTMLButtonElement;
		btn.click();
		expect(onOpenJoin).toHaveBeenCalled();
	});

	it("closes when the backdrop is clicked", () => {
		const { target } = mountCommandPalette();
		triggerCommandPalette();
		flush();
		expect(target.querySelector("input")).not.toBeNull();
		const dialog = target.querySelector("dialog") as HTMLElement;
		dialog.click();
		flush();
		expect(target.querySelector("input")).toBeNull();
	});
});
