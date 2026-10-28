import {
	test as base,
	expect,
	type Locator,
	type Page,
} from "@playwright/test";

type Tab = { label: string; landmark: (page: Page) => Locator };

const TABS: Tab[] = [
	{
		label: "Status",
		landmark: (p) => p.getByRole("heading", { name: "Device Status" }),
	},
	{
		label: "Folders",
		landmark: (p) =>
			p
				.getByText("No shared folders yet")
				.or(p.getByRole("button", { name: "Details" }))
				.first(),
	},
	{
		label: "Links",
		landmark: (p) => p.getByRole("heading", { name: "Active Links" }),
	},
	{
		label: "Shared with me",
		landmark: (p) =>
			p.getByRole("heading", { name: "Shared with me", exact: true }),
	},
	{
		label: "People",
		landmark: (p) => p.getByRole("heading", { name: "People", exact: true }),
	},
	{
		label: "Storage",
		landmark: (p) => p.getByRole("heading", { name: "Storage", exact: true }),
	},
];

const SHARE_ACTION = "Share a Folder";
const SHARE_DIALOG_TITLE = "New Shared Folder";
const JOIN_ACTION = "Join Shared Folder";
const JOIN_DIALOG_TITLE = "Add Shared Folder";
const MIN_TOUCH_TARGET_PX = 44;

const test = base.extend<{ consoleErrors: string[] }>({
	consoleErrors: [
		async ({ page }, use) => {
			const errors: string[] = [];
			page.on("console", (msg) => {
				if (msg.type() === "error") errors.push(`console: ${msg.text()}`);
			});
			page.on("pageerror", (err) => errors.push(`pageerror: ${err.message}`));
			page.on("response", (res) => {
				if (res.url().includes("/api/") && res.status() >= 500) {
					errors.push(`http ${res.status()}: ${res.url()}`);
				}
			});
			await use(errors);
			expect(errors, "no console/page/API errors during the scenario").toEqual(
				[],
			);
		},
		{ auto: true },
	],
});

function navItem(page: Page, label: string): Locator {
	return page
		.getByRole("button", { name: label, exact: true })
		.or(page.getByRole("link", { name: label, exact: true }))
		.first();
}

async function openNavIfCollapsed(page: Page) {
	const menu = page.getByRole("button", { name: /^(open )?menu$/i });
	if (await menu.isVisible().catch(() => false)) await menu.click();
}

async function goToTab(page: Page, label: string) {
	await openNavIfCollapsed(page);
	const item = navItem(page, label);
	await item.click();
	return item;
}

async function expectActive(item: Locator) {
	await expect
		.poll(async () => {
			const current = await item.getAttribute("aria-current");
			const cls = (await item.getAttribute("class")) ?? "";
			return current === "page" || cls.includes("nav-item-active");
		})
		.toBe(true);
}

function dialogPanel(page: Page, title: string): Locator {
	return page
		.getByRole("dialog", { name: title })
		.or(
			page
				.locator(".panel")
				.filter({ has: page.getByRole("heading", { name: title }) }),
		)
		.first();
}

async function openApp(page: Page) {
	const response = await page.goto("/", { waitUntil: "domcontentloaded" });
	expect(
		response?.status(),
		"app shell served (basic auth accepted)",
	).toBeLessThan(400);
	await expect(page).toHaveTitle(/Kinhive/);
	await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
	await expect(TABS[0].landmark(page)).toBeVisible();
}

test.describe("Kinhive UI smoke", () => {
	test.beforeEach(async ({ page }) => {
		await openApp(page);
	});

	test("logs in and lands on Status", async ({ page }) => {
		await openNavIfCollapsed(page);
		await expectActive(navItem(page, "Status"));
	});

	test("navigates all six tabs", async ({ page }) => {
		for (const tab of TABS) {
			const item = await goToTab(page, tab.label);
			await expectActive(item);
			await expect(tab.landmark(page), `${tab.label} content`).toBeVisible();
		}
	});

	test("desktop: nav is visible without a menu button", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "desktop", "desktop-only layout check");
		await expect(
			page.getByRole("navigation", { name: "Main navigation" }),
		).toBeVisible();
		await expect(
			page.getByRole("button", { name: /^(open )?menu$/i }),
		).toBeHidden();
	});

	test("mobile: menu button opens the drawer with focus on the current item", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only drawer behaviour");
		const menu = page.getByRole("button", { name: /^(open )?menu$/i });
		await expect(menu).toHaveAttribute("aria-expanded", "false");
		await menu.click();
		await expect(menu).toHaveAttribute("aria-expanded", "true");
		await expect(page.locator("main")).toHaveAttribute("inert", "");
		await expect(navItem(page, "Status")).toBeFocused();
	});

	test("mobile: Escape, scrim and item selection close the drawer and return focus", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only drawer behaviour");
		const menu = page.getByRole("button", { name: /^(open )?menu$/i });

		await menu.click();
		await page.keyboard.press("Escape");
		await expect(menu).toHaveAttribute("aria-expanded", "false");
		await expect(menu).toBeFocused();
		await expect(page.locator("main")).not.toHaveAttribute("inert", "");

		await menu.click();
		await page
			.getByRole("button", { name: "Close menu", exact: true })
			.click({ position: { x: 360, y: 400 } });
		await expect(menu).toHaveAttribute("aria-expanded", "false");
		await expect(menu).toBeFocused();

		await menu.click();
		await navItem(page, "Folders").click();
		await expect(menu).toHaveAttribute("aria-expanded", "false");
		await expect(menu).toBeFocused();
		await expect(TABS[1].landmark(page)).toBeVisible();
	});

	test("opens and closes the Share a Folder form", async ({ page }) => {
		await page.getByRole("button", { name: SHARE_ACTION, exact: true }).click();
		const dialog = dialogPanel(page, SHARE_DIALOG_TITLE);
		await expect(dialog).toBeVisible();
		await expect(
			dialog.getByLabel("Folder Name", { exact: true }),
		).toBeEditable();
		await expect(dialog.getByRole("textbox").nth(1)).toBeEditable();
		await expect(
			dialog.getByRole("button", { name: "Create", exact: true }),
		).toBeVisible();
		await dialog.getByRole("button", { name: "Cancel" }).click();
		await expect(
			page.getByRole("heading", { name: SHARE_DIALOG_TITLE }),
		).toBeHidden();
	});

	test("opens and closes the Join Shared Folder form", async ({ page }) => {
		await page.getByRole("button", { name: JOIN_ACTION, exact: true }).click();
		const dialog = dialogPanel(page, JOIN_DIALOG_TITLE);
		await expect(dialog).toBeVisible();
		await expect(dialog.getByLabel("Invite Link")).toBeEditable();
		await expect(
			dialog.getByRole("button", { name: "Add Folder", exact: true }),
		).toBeVisible();
		await dialog.getByRole("button", { name: "Close" }).click();
		await expect(
			page.getByRole("heading", { name: JOIN_DIALOG_TITLE }),
		).toBeHidden();
		await expect(
			page.getByRole("button", { name: JOIN_ACTION, exact: true }),
		).toBeFocused();
	});

	test("theme toggle flips, persists across reload, and restores", async ({
		page,
	}) => {
		const html = page.locator("html");
		const toggle = page.getByRole("button", {
			name: /^Switch to (dark|light) mode$/,
		});
		const initial = (await html.getAttribute("data-theme")) ?? "light";
		const next = initial === "dark" ? "light" : "dark";

		await expect(toggle).toHaveAccessibleName(`Switch to ${next} mode`);
		await toggle.click();
		await expect(html).toHaveAttribute("data-theme", next);
		await expect(toggle).toHaveAccessibleName(`Switch to ${initial} mode`);

		await page.reload({ waitUntil: "domcontentloaded" });
		await expect(html).toHaveAttribute("data-theme", next);

		await toggle.click();
		await expect(html).toHaveAttribute("data-theme", initial);
	});

	test("mobile: modal fits the viewport as a bottom sheet", async ({
		page,
	}) => {
		await page.setViewportSize({ width: 390, height: 844 });
		await page.getByRole("button", { name: SHARE_ACTION, exact: true }).click();

		const dialog = page.getByRole("dialog", { name: SHARE_DIALOG_TITLE });
		await expect(dialog).toBeVisible();
		const box = (await dialog.boundingBox())!;
		expect(box.width).toBeLessThanOrEqual(390);
		expect(box.height).toBeLessThanOrEqual(844 * 0.92 + 1);

		await expect(dialog.getByRole("heading")).toHaveCount(1);
		const closeBtn = dialog.getByRole("button", { name: "Close" });
		await expect(closeBtn).toHaveText("✕");
		const closeBox = (await closeBtn.boundingBox())!;
		expect(closeBox.width).toBeGreaterThanOrEqual(44);
		expect(closeBox.height).toBeGreaterThanOrEqual(44);

		const primary = dialog.getByRole("button", {
			name: "Create",
			exact: true,
		});
		const cancel = dialog.getByRole("button", { name: "Cancel" });
		await expect(primary).toBeVisible();
		const primaryBox = (await primary.boundingBox())!;
		const cancelBox = (await cancel.boundingBox())!;
		expect(primaryBox.y, "primary action is bottom-most").toBeGreaterThan(
			cancelBox.y,
		);

		const overflow = await page.evaluate(
			() =>
				document.documentElement.scrollWidth -
				document.documentElement.clientWidth,
		);
		expect(overflow, "no horizontal overflow").toBeLessThanOrEqual(0);
	});
});

test.describe("Known UX defects (expected to fail until redesign lands)", () => {
	test.beforeEach(async ({ page }) => {
		await openApp(page);
	});

	test("Escape closes the form dialog", async ({ page }) => {
		await page.getByRole("button", { name: SHARE_ACTION, exact: true }).click();
		await expect(
			page.getByRole("heading", { name: SHARE_DIALOG_TITLE }),
		).toBeVisible();
		await page.keyboard.press("Escape");
		await expect(
			page.getByRole("heading", { name: SHARE_DIALOG_TITLE }),
		).toBeHidden({
			timeout: 2_000,
		});
		await expect(
			page.getByRole("button", { name: SHARE_ACTION, exact: true }),
		).toBeFocused();
	});

	test("form dialogs expose role=dialog with an accessible name", async ({
		page,
	}) => {
		await page.getByRole("button", { name: JOIN_ACTION, exact: true }).click();
		await expect(
			page.getByRole("dialog", { name: JOIN_DIALOG_TITLE }),
		).toBeVisible({
			timeout: 2_000,
		});

		for (let i = 0; i < 12; i += 1) {
			await page.keyboard.press("Tab");
			const insideDialog = await page.evaluate(() => {
				const open = document.querySelector("dialog[open]");
				return (
					!!open &&
					!!document.activeElement &&
					open.contains(document.activeElement)
				);
			});
			expect(insideDialog, "focus stays inside the open dialog").toBe(true);
		}
	});

	test("mobile: no horizontal overflow on any tab", async ({ page }, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only layout check");
		const overflowByTab: Record<string, number> = {};
		for (const tab of TABS) {
			await goToTab(page, tab.label);
			await expect(tab.landmark(page)).toBeVisible();
			overflowByTab[tab.label] = await page.evaluate(
				() =>
					document.documentElement.scrollWidth -
					document.documentElement.clientWidth,
			);
		}
		expect(
			Object.values(overflowByTab).every((px) => px <= 0),
			JSON.stringify(overflowByTab),
		).toBe(true);
	});

	test("mobile: navigation does not push content below the fold", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only layout check");
		const box = await TABS[0].landmark(page).boundingBox();
		expect(box?.y ?? Infinity).toBeLessThan(page.viewportSize()!.height / 2);
	});

	test("navigation is a labelled landmark with one current item", async ({
		page,
	}) => {
		await openNavIfCollapsed(page);
		const nav = page.getByRole("navigation", { name: "Main navigation" });
		await expect(nav).toBeVisible();
		await expect(nav.locator('[aria-current="page"]')).toHaveCount(1);
		await expect(nav.locator("button[aria-current='page']")).toHaveCount(1);
	});

	test("mobile: interactive targets are at least 44px", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only layout check");
		const undersized = await page.evaluate((min) => {
			return [
				...document.querySelectorAll<HTMLElement>(
					"button, a[href], input, textarea, select",
				),
			]
				.filter((el) => el.offsetParent !== null)
				.map((el) => {
					const r = el.getBoundingClientRect();
					const name =
						el.getAttribute("aria-label") ??
						el.textContent?.trim() ??
						el.tagName;
					return { name, w: Math.round(r.width), h: Math.round(r.height) };
				})
				.filter((t) => t.w < min || t.h < min);
		}, MIN_TOUCH_TARGET_PX);
		expect(undersized).toEqual([]);
	});
});
