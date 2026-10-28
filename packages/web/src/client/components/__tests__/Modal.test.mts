// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import { mountComponent } from "../../testUtils/mountComponent.mts";
import { ModalHarness } from "../../testUtils/ModalHarness.tsrx";

function mountModal(props?: { onClose?: () => void; busy?: boolean }) {
	const target = document.createElement("div");
	document.body.append(target);
	const cleanup = mountComponent(ModalHarness, {
		target,
		props: { onClose: props?.onClose, busy: props?.busy } as never,
	});
	return {
		target,
		cleanup,
		dialog: target.querySelector("dialog") as HTMLDialogElement,
		trigger: target.querySelector("#harness-trigger") as HTMLButtonElement,
	};
}

function click(el: HTMLElement) {
	flushSync(() => {
		el.click();
	});
}

function pressEscape(el: HTMLElement) {
	flushSync(() => {
		el.dispatchEvent(
			new KeyboardEvent("keydown", {
				key: "Escape",
				bubbles: true,
				cancelable: true,
			}),
		);
	});
}

function closeButton(target: HTMLElement) {
	return target.querySelector(
		'button[aria-label="Close"]',
	) as HTMLButtonElement;
}

describe("Modal", () => {
	it("renders no body content while closed", () => {
		const { dialog, target } = mountModal();
		expect(dialog.open).toBe(false);
		expect(target.querySelector("#harness-field")).toBeNull();
	});

	it("opens via showModal() when isOpen flips and closes again", () => {
		const showModal = vi.spyOn(HTMLDialogElement.prototype, "showModal");
		const { target, dialog, trigger } = mountModal();

		click(trigger);
		expect(showModal).toHaveBeenCalled();
		expect(dialog.open).toBe(true);
		expect(target.querySelector("#harness-field")).not.toBeNull();

		click(closeButton(target));
		expect(dialog.open).toBe(false);
		expect(target.querySelector("#harness-field")).toBeNull();
	});

	it("labels the dialog with its rendered title via aria-labelledby", () => {
		const { dialog } = mountModal();
		const titleId = dialog.getAttribute("aria-labelledby");
		expect(titleId).toBeTruthy();
		const title = dialog.querySelector(`#${titleId}`);
		expect(title?.tagName).toBe("H2");
		expect(title?.textContent).toBe("Probe dialog");
	});

	it("calls onClose on Escape and on the close button", () => {
		const onClose = vi.fn();
		const { target, trigger } = mountModal({ onClose });

		click(trigger);
		pressEscape(target.querySelector("#harness-field") as HTMLElement);
		expect(onClose).toHaveBeenCalledTimes(1);

		click(trigger);
		click(closeButton(target));
		expect(onClose).toHaveBeenCalledTimes(2);
	});

	it("ignores close attempts while busy", () => {
		const onClose = vi.fn();
		const { target, dialog, trigger } = mountModal({ onClose, busy: true });

		click(trigger);
		expect(dialog.open).toBe(true);
		expect(closeButton(target).disabled).toBe(true);
		pressEscape(target.querySelector("#harness-field") as HTMLElement);
		expect(onClose).not.toHaveBeenCalled();
		expect(dialog.open).toBe(true);
	});

	it("focuses the first field on open and restores focus to the trigger", () => {
		const { target, trigger } = mountModal();

		trigger.focus();
		click(trigger);
		expect(document.activeElement).toBe(target.querySelector("#harness-field"));

		pressEscape(target.querySelector("#harness-field") as HTMLElement);
		expect(document.activeElement).toBe(trigger);
	});
});
