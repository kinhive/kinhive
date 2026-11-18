// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type {
	MountInfo,
	Share,
	TicketConstraint,
} from "../../api-contracts.mts";
import { t, tf } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { IssueTicketForm, parseTicketExpiry } from "../IssueTicketForm.tsrx";

const FIXED_NOW = new Date("2026-11-18T12:00:00.000Z").getTime();

const RW_SHARE: Share = {
	id: "share-rw",
	name: "Project Docs",
	capability: "Write",
	createdAt: null,
	rootPath: "/mnt/rw/docs",
};

const RO_SHARE: Share = {
	id: "share-ro",
	name: "Archive",
	capability: "Read",
	createdAt: null,
	rootPath: "/mnt/ro/archive",
};

const UNNAMED_SHARE: Share = {
	id: "share-unnamed-id",
	name: "",
	capability: "Read",
	createdAt: null,
	rootPath: null,
};

const MOUNTS: MountInfo[] = [
	{
		fsType: "ext4",
		isDirectory: true,
		isReadOnly: false,
		source: "/dev/sda1",
		target: "/mnt/rw",
	},
	{
		fsType: "ext4",
		isDirectory: true,
		isReadOnly: true,
		source: "/dev/sda2",
		target: "/mnt/ro",
	},
];

function toLocalInputValue(date: Date): string {
	const offsetMs = date.getTimezoneOffset() * 60000;
	return new Date(date.getTime() - offsetMs).toISOString().slice(0, 16);
}

async function flushAsync(): Promise<void> {
	await Promise.resolve();
	await Promise.resolve();
	flushSync();
}

type IssueTicketFn = (
	shareId: string,
	mode: "Read" | "Write",
	expiresAt?: string,
	constraints?: TicketConstraint[],
) => Promise<void>;

function mountForm(overrides?: {
	shares?: Share[];
	mounts?: MountInfo[];
	onIssueTicket?: IssueTicketFn;
}) {
	const target = document.createElement("div");
	document.body.append(target);
	const onIssueTicket = vi.fn<IssueTicketFn>(
		overrides?.onIssueTicket ?? (async () => {}),
	);

	mountComponent(IssueTicketForm, {
		target,
		props: {
			shares: overrides?.shares ?? [RW_SHARE, RO_SHARE, UNNAMED_SHARE],
			mounts: overrides?.mounts ?? MOUNTS,
			onIssueTicket,
		},
	});
	flushSync();

	return { target, onIssueTicket };
}

function selectByLabel(
	target: HTMLElement,
	labelText: string,
): HTMLSelectElement {
	const label = Array.from(target.querySelectorAll("label")).find((el) =>
		el.textContent?.includes(labelText),
	);
	const select = label?.querySelector("select");
	if (!select) {
		throw new Error(`select not found for label: ${labelText}`);
	}
	return select;
}

function expiresInput(target: HTMLElement): HTMLInputElement {
	const input = target.querySelector<HTMLInputElement>(
		'input[type="datetime-local"]',
	);
	if (!input) {
		throw new Error("datetime-local input not rendered");
	}
	return input;
}

function maxUsesInput(target: HTMLElement): HTMLInputElement | null {
	return target.querySelector<HTMLInputElement>('input[type="number"]');
}

function submitButton(target: HTMLElement): HTMLButtonElement {
	const button = target.querySelector<HTMLButtonElement>("button");
	if (!button) {
		throw new Error("submit button not rendered");
	}
	return button;
}

function errorAlert(target: HTMLElement): HTMLElement | null {
	return target.querySelector<HTMLElement>('[role="alert"]');
}

function setSelectValue(select: HTMLSelectElement, value: string): void {
	flushSync(() => {
		select.value = value;
		select.dispatchEvent(new Event("input", { bubbles: true }));
	});
}

function setInputValue(input: HTMLInputElement, value: string): void {
	flushSync(() => {
		input.value = value;
		input.dispatchEvent(new Event("input", { bubbles: true }));
	});
}

function setRawInputValue(input: HTMLInputElement, value: string): void {
	flushSync(() => {
		Object.defineProperty(input, "value", {
			value,
			writable: true,
			configurable: true,
		});
		input.dispatchEvent(new Event("input", { bubbles: true }));
	});
}

async function clickAndSettle(button: HTMLButtonElement): Promise<void> {
	flushSync(() => {
		button.click();
	});
	await flushAsync();
}

describe("parseTicketExpiry", () => {
	it("returns none for empty or whitespace-only input", () => {
		expect(parseTicketExpiry("", FIXED_NOW)).toEqual({ kind: "none" });
		expect(parseTicketExpiry("   ", FIXED_NOW)).toEqual({ kind: "none" });
	});

	it("returns invalid for malformed or out-of-range dates", () => {
		expect(parseTicketExpiry("not-a-date", FIXED_NOW)).toEqual({
			kind: "invalid",
			message: "Invalid expiration date.",
		});
		expect(parseTicketExpiry("2026-13-01T12:00", FIXED_NOW)).toEqual({
			kind: "invalid",
			message: "Invalid expiration date.",
		});
		expect(parseTicketExpiry("999999-01-01T00:00", FIXED_NOW)).toEqual({
			kind: "invalid",
			message: "Invalid expiration date.",
		});
		expect(parseTicketExpiry("20000-01-01T00:00", FIXED_NOW)).toEqual({
			kind: "invalid",
			message: "Invalid expiration date.",
		});
	});

	it("returns invalid when the timestamp is equal to or before now", () => {
		const exactNow = new Date(FIXED_NOW).toISOString();
		const past = new Date(FIXED_NOW - 60_000).toISOString();

		expect(parseTicketExpiry(exactNow, FIXED_NOW)).toEqual({
			kind: "invalid",
			message: "Expiration date must be in the future.",
		});
		expect(parseTicketExpiry(past, FIXED_NOW)).toEqual({
			kind: "invalid",
			message: "Expiration date must be in the future.",
		});
	});

	it("returns valid with ISO timestamp and epoch ms for a future date", () => {
		const futureLocal = toLocalInputValue(new Date(FIXED_NOW + 3_600_000));
		const expectedDate = new Date(futureLocal);

		expect(parseTicketExpiry(futureLocal, FIXED_NOW)).toEqual({
			kind: "valid",
			iso: expectedDate.toISOString(),
			ms: expectedDate.getTime(),
		});
	});
});

describe("IssueTicketForm", () => {
	beforeEach(() => {
		vi.useFakeTimers();
		vi.setSystemTime(FIXED_NOW);
	});

	afterEach(() => {
		document.body.innerHTML = "";
		vi.useRealTimers();
		vi.restoreAllMocks();
	});

	it("renders initial controls, defaults expiry to +1h, disables submit without folder, and falls back to share id", () => {
		const { target } = mountForm();

		expect(target.querySelector("h2")?.textContent).toContain(t("issue.title"));

		const folderSelect = selectByLabel(target, t("issue.folder"));
		const optionTexts = Array.from(folderSelect.options).map((o) =>
			o.textContent?.trim(),
		);
		expect(optionTexts).toEqual([
			t("issue.selectFolder"),
			"Project Docs",
			"Archive",
			"share-unnamed-id",
		]);

		expect(expiresInput(target).value).toBe(
			toLocalInputValue(new Date(FIXED_NOW + 60 * 60 * 1000)),
		);
		expect(maxUsesInput(target)).toBeNull();
		expect(errorAlert(target)).toBeNull();

		const button = submitButton(target);
		expect(button.disabled).toBe(true);
		expect(button.textContent).toContain(t("issue.title"));

		setSelectValue(folderSelect, RW_SHARE.id);
		expect(button.disabled).toBe(false);
	});

	it("submits default +1h expiry and single-use constraints, then resets the form", async () => {
		const { target, onIssueTicket } = mountForm();
		const folderSelect = selectByLabel(target, t("issue.folder"));
		const defaultLocal = toLocalInputValue(
			new Date(FIXED_NOW + 60 * 60 * 1000),
		);

		setSelectValue(folderSelect, RW_SHARE.id);
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).toHaveBeenCalledTimes(1);
		expect(onIssueTicket).toHaveBeenCalledWith(
			RW_SHARE.id,
			"Read",
			new Date(defaultLocal).toISOString(),
			[
				{ type: "max_uses", max: 1 },
				{ type: "expires_after", durationSecs: 3600 },
			],
		);

		expect(folderSelect.value).toBe("");
		expect(selectByLabel(target, t("issue.accessLevel")).value).toBe("Read");
		expect(selectByLabel(target, t("issue.reusePolicy")).value).toBe("single");
		expect(expiresInput(target).value).toBe(defaultLocal);
		expect(submitButton(target).disabled).toBe(true);
		expect(errorAlert(target)).toBeNull();
	});

	it("submits without expiresAt or expires_after when expiry is empty or whitespace", async () => {
		const { target, onIssueTicket } = mountForm();
		const folderSelect = selectByLabel(target, t("issue.folder"));

		setSelectValue(folderSelect, RW_SHARE.id);
		setInputValue(expiresInput(target), "");
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).toHaveBeenCalledTimes(1);
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Read",
			undefined,
			[{ type: "max_uses", max: 1 }],
		);

		setSelectValue(folderSelect, RW_SHARE.id);
		setRawInputValue(expiresInput(target), "   ");
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).toHaveBeenCalledTimes(2);
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Read",
			undefined,
			[{ type: "max_uses", max: 1 }],
		);
		expect(errorAlert(target)).toBeNull();
	});

	it("submits a custom valid future expiry (+2h)", async () => {
		const { target, onIssueTicket } = mountForm();
		const customLocal = toLocalInputValue(
			new Date(FIXED_NOW + 2 * 60 * 60 * 1000),
		);

		setSelectValue(selectByLabel(target, t("issue.folder")), RW_SHARE.id);
		setInputValue(expiresInput(target), customLocal);
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).toHaveBeenCalledTimes(1);
		expect(onIssueTicket).toHaveBeenCalledWith(
			RW_SHARE.id,
			"Read",
			new Date(customLocal).toISOString(),
			[
				{ type: "max_uses", max: 1 },
				{ type: "expires_after", durationSecs: 7200 },
			],
		);
	});

	it("blocks malformed expiresAt with an inline alert without throwing or wiping inputs", async () => {
		const { target, onIssueTicket } = mountForm();
		const folderSelect = selectByLabel(target, t("issue.folder"));
		const accessSelect = selectByLabel(target, t("issue.accessLevel"));

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(accessSelect, "Write");
		setRawInputValue(expiresInput(target), "not-a-date");
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).not.toHaveBeenCalled();
		expect(errorAlert(target)?.textContent).toBe("Invalid expiration date.");
		expect(folderSelect.value).toBe(RW_SHARE.id);
		expect(accessSelect.value).toBe("Write");
		expect(submitButton(target).disabled).toBe(false);
	});

	it("blocks past and current-time expiresAt with an inline alert and never emits durationSecs: 1", async () => {
		const { target, onIssueTicket } = mountForm();
		const folderSelect = selectByLabel(target, t("issue.folder"));

		setSelectValue(folderSelect, RW_SHARE.id);
		setInputValue(
			expiresInput(target),
			toLocalInputValue(new Date(FIXED_NOW - 60 * 60 * 1000)),
		);
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).not.toHaveBeenCalled();
		expect(errorAlert(target)?.textContent).toBe(
			"Expiration date must be in the future.",
		);

		setInputValue(expiresInput(target), toLocalInputValue(new Date(FIXED_NOW)));
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).not.toHaveBeenCalled();
		expect(errorAlert(target)?.textContent).toBe(
			"Expiration date must be in the future.",
		);
	});

	it("clears inline errors on expiresAt, shareId, and mode input and allows valid resubmission", async () => {
		const { target, onIssueTicket } = mountForm();
		const folderSelect = selectByLabel(target, t("issue.folder"));
		const accessSelect = selectByLabel(target, t("issue.accessLevel"));
		const dateInput = expiresInput(target);

		setSelectValue(folderSelect, RW_SHARE.id);
		setRawInputValue(dateInput, "not-a-date");
		await clickAndSettle(submitButton(target));
		expect(errorAlert(target)?.textContent).toBe("Invalid expiration date.");

		const validLocal = toLocalInputValue(new Date(FIXED_NOW + 60 * 60 * 1000));
		setInputValue(dateInput, validLocal);
		expect(errorAlert(target)).toBeNull();

		setSelectValue(folderSelect, RO_SHARE.id);
		setSelectValue(accessSelect, "Write");
		await clickAndSettle(submitButton(target));
		expect(errorAlert(target)?.textContent).toContain(
			tf("issue.readOnlyEditError", {
				path: "/mnt/ro/archive",
				target: "/mnt/ro",
			}),
		);

		setSelectValue(accessSelect, "Read");
		expect(errorAlert(target)).toBeNull();

		setSelectValue(folderSelect, RO_SHARE.id);
		setSelectValue(accessSelect, "Write");
		await clickAndSettle(submitButton(target));
		expect(errorAlert(target)).not.toBeNull();

		setSelectValue(folderSelect, RW_SHARE.id);
		expect(errorAlert(target)).toBeNull();

		await clickAndSettle(submitButton(target));
		expect(onIssueTicket).toHaveBeenCalledTimes(1);
		expect(onIssueTicket).toHaveBeenCalledWith(
			RW_SHARE.id,
			"Write",
			new Date(validLocal).toISOString(),
			[
				{ type: "max_uses", max: 1 },
				{ type: "expires_after", durationSecs: 3600 },
			],
		);
	});

	it("supports reusable and limited maxUses policies with fallback to 5 on invalid input", async () => {
		const { target, onIssueTicket } = mountForm();
		const folderSelect = selectByLabel(target, t("issue.folder"));
		const reuseSelect = selectByLabel(target, t("issue.reusePolicy"));

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(reuseSelect, "reusable");
		setInputValue(expiresInput(target), "");
		expect(maxUsesInput(target)).toBeNull();

		await clickAndSettle(submitButton(target));
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Read",
			undefined,
			[],
		);

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(reuseSelect, "limited");
		setInputValue(expiresInput(target), "");
		const limitedInput = maxUsesInput(target);
		expect(limitedInput).not.toBeNull();
		expect(limitedInput?.value).toBe("5");

		setInputValue(limitedInput!, "12");
		await clickAndSettle(submitButton(target));
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Read",
			undefined,
			[{ type: "max_uses", max: 12 }],
		);

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(reuseSelect, "limited");
		setInputValue(expiresInput(target), "");
		setInputValue(maxUsesInput(target)!, "0");
		await clickAndSettle(submitButton(target));
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Read",
			undefined,
			[{ type: "max_uses", max: 5 }],
		);
	});

	it("blocks negative, fractional, out-of-range, and non-finite maxUses in limited mode with an inline alert", async () => {
		const invalidCases = [
			{ value: "-3", raw: false },
			{ value: "2.5", raw: false },
			{ value: "1", raw: false },
			{ value: "10001", raw: false },
			{ value: "Infinity", raw: true },
		];

		for (const testCase of invalidCases) {
			const { target, onIssueTicket } = mountForm();
			const folderSelect = selectByLabel(target, t("issue.folder"));
			const accessSelect = selectByLabel(target, t("issue.accessLevel"));
			const reuseSelect = selectByLabel(target, t("issue.reusePolicy"));

			setSelectValue(folderSelect, RW_SHARE.id);
			setSelectValue(accessSelect, "Write");
			setSelectValue(reuseSelect, "limited");
			setInputValue(expiresInput(target), "");

			const limitedInput = maxUsesInput(target)!;
			if (testCase.raw) {
				setRawInputValue(limitedInput, testCase.value);
			} else {
				setInputValue(limitedInput, testCase.value);
			}

			await clickAndSettle(submitButton(target));

			expect(onIssueTicket).not.toHaveBeenCalled();
			expect(errorAlert(target)?.textContent).toBe(
				"Maximum uses must be a whole number between 2 and 10000.",
			);
			expect(folderSelect.value).toBe(RW_SHARE.id);
			expect(accessSelect.value).toBe("Write");
			expect(reuseSelect.value).toBe("limited");
			if (!testCase.raw) {
				expect(maxUsesInput(target)?.value).toBe(testCase.value);
			}
			expect(submitButton(target).disabled).toBe(false);

			target.remove();
		}
	});

	it("clears maxUses error when maxUses or reuseMode changes and submits cleanly once corrected", async () => {
		const { target, onIssueTicket } = mountForm();
		const folderSelect = selectByLabel(target, t("issue.folder"));
		const accessSelect = selectByLabel(target, t("issue.accessLevel"));
		const reuseSelect = selectByLabel(target, t("issue.reusePolicy"));

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(accessSelect, "Write");
		setSelectValue(reuseSelect, "limited");
		setInputValue(expiresInput(target), "");
		setInputValue(maxUsesInput(target)!, "-3");
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).not.toHaveBeenCalled();
		expect(errorAlert(target)?.textContent).toBe(
			"Maximum uses must be a whole number between 2 and 10000.",
		);

		setInputValue(maxUsesInput(target)!, "12");
		expect(errorAlert(target)).toBeNull();

		await clickAndSettle(submitButton(target));
		expect(onIssueTicket).toHaveBeenCalledTimes(1);
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Write",
			undefined,
			[{ type: "max_uses", max: 12 }],
		);

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(reuseSelect, "limited");
		setInputValue(expiresInput(target), "");
		setInputValue(maxUsesInput(target)!, "10001");
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).toHaveBeenCalledTimes(1);
		expect(errorAlert(target)?.textContent).toBe(
			"Maximum uses must be a whole number between 2 and 10000.",
		);

		setSelectValue(reuseSelect, "single");
		expect(errorAlert(target)).toBeNull();
		expect(maxUsesInput(target)).toBeNull();

		await clickAndSettle(submitButton(target));
		expect(onIssueTicket).toHaveBeenCalledTimes(2);
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Read",
			undefined,
			[{ type: "max_uses", max: 1 }],
		);
	});

	it("accepts boundary maxUses values 2 and 10000 in limited mode", async () => {
		const { target, onIssueTicket } = mountForm();
		const folderSelect = selectByLabel(target, t("issue.folder"));
		const reuseSelect = selectByLabel(target, t("issue.reusePolicy"));

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(reuseSelect, "limited");
		setInputValue(expiresInput(target), "");
		setInputValue(maxUsesInput(target)!, "2");
		await clickAndSettle(submitButton(target));

		expect(errorAlert(target)).toBeNull();
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Read",
			undefined,
			[{ type: "max_uses", max: 2 }],
		);

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(reuseSelect, "limited");
		setInputValue(expiresInput(target), "");
		setInputValue(maxUsesInput(target)!, "10000");
		await clickAndSettle(submitButton(target));

		expect(errorAlert(target)).toBeNull();
		expect(onIssueTicket).toHaveBeenLastCalledWith(
			RW_SHARE.id,
			"Read",
			undefined,
			[{ type: "max_uses", max: 10000 }],
		);
	});

	it("blocks Write mode on a read-only mount with localized error", async () => {
		const { target, onIssueTicket } = mountForm();

		setSelectValue(selectByLabel(target, t("issue.folder")), RO_SHARE.id);
		setSelectValue(selectByLabel(target, t("issue.accessLevel")), "Write");
		await clickAndSettle(submitButton(target));

		expect(onIssueTicket).not.toHaveBeenCalled();
		expect(errorAlert(target)?.textContent).toBe(
			tf("issue.readOnlyEditError", {
				path: "/mnt/ro/archive",
				target: "/mnt/ro",
			}),
		);
	});

	it("disables controls while busy, ignores duplicate clicks, and preserves inputs on rejection", async () => {
		let rejectFn!: (reason?: unknown) => void;
		const deferred = new Promise<void>((_, reject) => {
			rejectFn = reject;
		});
		const onIssueTicket = vi.fn<IssueTicketFn>(() => deferred);
		const { target } = mountForm({ onIssueTicket });

		const folderSelect = selectByLabel(target, t("issue.folder"));
		const accessSelect = selectByLabel(target, t("issue.accessLevel"));
		const reuseSelect = selectByLabel(target, t("issue.reusePolicy"));
		const dateInput = expiresInput(target);
		const button = submitButton(target);

		setSelectValue(folderSelect, RW_SHARE.id);
		setSelectValue(accessSelect, "Write");

		flushSync(() => {
			button.click();
		});

		expect(button.disabled).toBe(true);
		expect(button.textContent).toContain(t("issue.creating"));
		expect(folderSelect.disabled).toBe(true);
		expect(accessSelect.disabled).toBe(true);
		expect(reuseSelect.disabled).toBe(true);
		expect(dateInput.disabled).toBe(true);

		flushSync(() => {
			button.click();
		});
		expect(onIssueTicket).toHaveBeenCalledTimes(1);

		rejectFn(new Error("request failed"));
		await flushAsync();

		expect(button.disabled).toBe(false);
		expect(button.textContent).toContain(t("issue.title"));
		expect(folderSelect.disabled).toBe(false);
		expect(folderSelect.value).toBe(RW_SHARE.id);
		expect(accessSelect.value).toBe("Write");
	});
});
