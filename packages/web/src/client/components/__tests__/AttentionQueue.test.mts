// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import type { AttentionQueue as Queue } from "../../home/attentionQueue.mts";
import { t, tf } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { AttentionQueue } from "../AttentionQueue.tsrx";

function item(overrides: Partial<Queue["items"][number]> = {}) {
	return {
		key: "conflict:s1",
		kind: "conflict" as const,
		shareId: "s1",
		shareName: "Docs",
		count: 2,
		detail: "",
		action: "resolve" as const,
		at: Date.parse("2026-11-13T10:00:00Z"),
		...overrides,
	};
}

function mount(
	queue: Queue,
	handlers: Partial<{
		onOpenFolder: (shareId: string) => void;
		onShowInvites: () => void;
	}> = {},
) {
	const target = document.createElement("div");
	mountComponent(AttentionQueue, {
		target,
		props: {
			queue,
			onOpenFolder: handlers.onOpenFolder ?? vi.fn(),
			onShowInvites: handlers.onShowInvites ?? vi.fn(),
		},
	});
	flushSync();
	return target;
}

// Spec: specs/ui-components.md § "Attention Queue" [ATTN-001, ATTN-002]
describe("AttentionQueue", () => {
	it("renders nothing when the queue is empty", () => {
		const el = mount({ items: [], overflow: 0, total: 0 });
		// Ripple leaves comment anchors behind; what matters is that no element
		// and no text is drawn — no empty box, no "all good" card.
		expect(el.querySelector("*")).toBeNull();
		expect(el.textContent?.trim()).toBe("");
	});

	it("renders one row per item with its folder and action", () => {
		const el = mount({
			items: [item()],
			overflow: 0,
			total: 1,
		});
		expect(el.textContent).toContain(t("attention.title"));
		expect(el.textContent).toContain(`2 ${t("conflict.many")}`);
		expect(el.textContent).toContain(tf("attention.folder", { name: "Docs" }));
		expect(el.textContent).toContain(t("attention.resolve"));
	});

	it("uses the singular conflict label for one conflict", () => {
		const el = mount({
			items: [item({ count: 1 })],
			overflow: 0,
			total: 1,
		});
		expect(el.textContent).toContain(`1 ${t("conflict.one")}`);
	});

	it("labels a sync error and its backend detail", () => {
		const el = mount({
			items: [
				item({
					key: "sync-error:s1",
					kind: "sync-error",
					count: 0,
					detail: "2 of 10 shared file(s) could not be fetched",
					action: "inspect",
				}),
			],
			overflow: 0,
			total: 1,
		});
		expect(el.textContent).toContain(t("attention.syncError"));
		expect(el.textContent).toContain("could not be fetched");
		expect(el.textContent).toContain(t("attention.inspect"));
	});

	it("labels a stall", () => {
		const el = mount({
			items: [
				item({
					key: "stalled:s1",
					kind: "stalled",
					count: 0,
					action: "inspect",
				}),
			],
			overflow: 0,
			total: 1,
		});
		expect(el.textContent).toContain(t("attention.stalled"));
	});

	it("labels an expiring invite with its date", () => {
		const at = Date.parse("2026-11-14T09:00:00Z");
		const el = mount({
			items: [
				item({
					key: "invite:t1",
					kind: "invite",
					count: 0,
					action: "show",
					at,
				}),
			],
			overflow: 0,
			total: 1,
		});
		expect(el.textContent).toContain(
			tf("attention.invite", { date: new Date(at).toLocaleDateString() }),
		);
		expect(el.textContent).toContain(t("attention.show"));
	});

	it("opens the folder for a resolve action", () => {
		const onOpenFolder = vi.fn();
		const el = mount(
			{ items: [item()], overflow: 0, total: 1 },
			{ onOpenFolder },
		);
		const button = el.querySelector("button") as HTMLButtonElement;
		flushSync(() => button.click());
		expect(onOpenFolder).toHaveBeenCalledWith("s1");
	});

	it("opens the invites tab for a show action", () => {
		const onShowInvites = vi.fn();
		const el = mount(
			{
				items: [item({ key: "invite:t1", kind: "invite", action: "show" })],
				overflow: 0,
				total: 1,
			},
			{ onShowInvites },
		);
		flushSync(() => (el.querySelector("button") as HTMLButtonElement).click());
		expect(onShowInvites).toHaveBeenCalledTimes(1);
	});

	it("reports the overflow beyond the cap", () => {
		const el = mount({
			items: [item()],
			overflow: 3,
			total: 4,
		});
		expect(el.textContent).toContain(tf("attention.more", { count: 3 }));
	});

	it("draws no overflow line when everything fits", () => {
		const el = mount({ items: [item()], overflow: 0, total: 1 });
		expect(el.textContent).not.toContain(tf("attention.more", { count: 0 }));
	});
});

// Spec: specs/ui-components.md § "Attention Queue" [ATTN-004]
describe("AttentionQueue live region", () => {
	it("announces the total through one polite status element", () => {
		const el = mount({ items: [item()], overflow: 2, total: 3 });
		const live = el.querySelectorAll('[aria-live="polite"]');
		expect(live).toHaveLength(1);
		expect(live[0].getAttribute("role")).toBe("status");
		expect(live[0].textContent).toContain(
			tf("attention.summary", { count: 3 }),
		);
	});

	it("keeps the live text a function of the count only, so a re-render of the same count is silent", () => {
		const first = mount({ items: [item()], overflow: 0, total: 1 });
		const second = mount({
			items: [item({ at: Date.parse("2026-11-13T11:00:00Z") })],
			overflow: 0,
			total: 1,
		});
		const text = (el: HTMLElement) =>
			el.querySelector('[data-testid="AttentionCount"]')?.textContent;
		expect(text(first)).toBe(text(second));
	});
});
