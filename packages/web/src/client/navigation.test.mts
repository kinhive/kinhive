// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import { mountComponent } from "./testUtils/mountComponent.mts";
import { CommandPalette } from "./components/CommandPalette.tsrx";
import { t } from "./i18n/index.mts";
import { NAV_ITEMS } from "./navigation.mts";
import type { WorkspaceTab } from "./types.mts";

const ALL_TABS: Record<WorkspaceTab, true> = {
	status: true,
	folders: true,
	shared: true,
	links: true,
	people: true,
	network: true,
	storage: true,
};

describe("navigation source", () => {
	it("declares every workspace tab exactly once", () => {
		const ids = NAV_ITEMS.map((item) => item.id);
		expect(new Set(ids)).toEqual(new Set(Object.keys(ALL_TABS)));
		expect(ids).toHaveLength(Object.keys(ALL_TABS).length);
	});

	it("labels every item", () => {
		for (const item of NAV_ITEMS) {
			expect(item.label.length).toBeGreaterThan(0);
		}
	});

	it("feeds the command palette navigation commands", () => {
		const target = document.createElement("div");
		document.body.append(target);
		mountComponent(CommandPalette, {
			target,
			props: {
				onNavigate: vi.fn() as (tab: WorkspaceTab) => void,
				onOpenCreate: vi.fn(),
				onOpenJoin: vi.fn(),
			},
		});
		flushSync(() => {
			window.dispatchEvent(
				new KeyboardEvent("keydown", {
					key: "k",
					ctrlKey: true,
					bubbles: true,
				}),
			);
		});
		flushSync();
		const labels = Array.from(target.querySelectorAll("button.action-row")).map(
			(el) => el.textContent?.trim(),
		);
		for (const item of NAV_ITEMS) {
			expect(labels).toContain(`${t("command.goTo")} ${item.label}`);
		}
	});
});
