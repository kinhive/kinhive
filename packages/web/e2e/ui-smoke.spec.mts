import {
	test as base,
	expect,
	type Locator,
	type Page,
} from "@playwright/test";

type Tab = { label: string; landmark: (page: Page) => Locator };

const TABS: Tab[] = [
	{
		label: "Przegląd",
		landmark: (p) => p.getByRole("heading", { name: "To urządzenie" }),
	},
	{
		label: "Moje foldery",
		landmark: (p) =>
			p
				.getByText("No shared folders yet")
				.or(p.getByRole("button", { name: "Szczegóły" }))
				.first(),
	},
	{
		label: "Zaproszenia",
		landmark: (p) => p.getByRole("heading", { name: "Aktywne zaproszenia" }),
	},
	{
		label: "Udostępnione mi",
		landmark: (p) =>
			p.getByRole("heading", { name: "Udostępnione mi", exact: true }),
	},
	{
		label: "Osoby z dostępem",
		landmark: (p) =>
			p.getByRole("heading", { name: "Osoby z dostępem", exact: true }),
	},
	{
		label: "Lokalizacje",
		landmark: (p) =>
			p.getByRole("heading", { name: "Lokalizacje", exact: true }),
	},
];

const SHARE_ACTION = "Udostępnij folder";
const SHARE_DIALOG_TITLE = "Udostępnij folder";
const SHARE_SUBMIT = "Udostępnij";
const SHARE_NAME_LABEL = "Nazwa";
const JOIN_ACTION = "Dodaj z linku";
const JOIN_DIALOG_TITLE = "Dodaj folder z linku";
const JOIN_SUBMIT = "Dodaj";
const JOIN_LINK_LABEL = "Link zaproszenia";
const LINKS_STATUS_WORDS = ["Aktywny", "Wykorzystany", "Wyłączony"];
const LOCATIONS_TAB_LABEL = "Lokalizacje";

// A mounts payload as the container image ships it: real folder mounts plus
// the system-file bind mounts that must never be offered as destinations.
const MOUNTS_WITH_FILE_BINDS = [
	{
		source: "/dev/mapper/vg-root",
		target: "/",
		fsType: "ext4",
		isReadOnly: false,
	},
	{ source: "/dev/sda1", target: "/home", fsType: "ext4", isReadOnly: false },
	{
		source: "/dev/mapper/vg-data",
		target: "/srv/data",
		fsType: "ext4",
		isReadOnly: false,
	},
	{
		source: "/dev/mapper/vg-root",
		target: "/etc/hostname",
		fsType: "ext4",
		isReadOnly: false,
	},
	{
		source: "/dev/mapper/vg-root",
		target: "/etc/hosts",
		fsType: "ext4",
		isReadOnly: false,
	},
	{
		source: "/dev/mapper/vg-root",
		target: "/etc/resolv.conf",
		fsType: "ext4",
		isReadOnly: false,
	},
];
const THEME_TO_DARK = "Przełącz na tryb ciemny";
const THEME_TO_LIGHT = "Switch to light mode";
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
	await expect(menu.or(navItem(page, TABS[0].label)).first()).toBeVisible({
		timeout: 15_000,
	});
	if (!(await menu.isVisible())) return;
	for (let attempt = 0; attempt < 3; attempt += 1) {
		await menu.click({ timeout: 5_000 }).catch(() => {});
		if ((await menu.getAttribute("aria-expanded")) === "true") return;
	}
	await expect(menu).toHaveAttribute("aria-expanded", "true");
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

	// Spec: specs/ui-components.md § "Boot Sequence" [UISHELL-004]
	test("logs in and lands on Status", async ({ page }) => {
		await openNavIfCollapsed(page);
		await expectActive(navItem(page, TABS[0].label));
	});

	test("navigates all six tabs", async ({ page }) => {
		for (const tab of TABS) {
			const item = await goToTab(page, tab.label);
			await expectActive(item);
			await expect(tab.landmark(page), `${tab.label} content`).toBeVisible();
		}
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-002, NAVDRAW-007]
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

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-001, NAVDRAW-003]
	test("mobile: menu button opens the drawer with focus on the current item", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only drawer behaviour");
		const menu = page.getByRole("button", { name: /^(open )?menu$/i });
		await expect(menu).toHaveAttribute("aria-expanded", "false");
		await menu.click();
		await expect(menu).toHaveAttribute("aria-expanded", "true");
		await expect(page.locator("main")).toHaveAttribute("inert", "");
		await expect(navItem(page, TABS[0].label)).toBeFocused();
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-004, NAVDRAW-005, NAVDRAW-006]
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
		await navItem(page, TABS[1].label).click();
		await expect(menu).toHaveAttribute("aria-expanded", "false");
		await expect(menu).toBeFocused();
		await expect(TABS[1].landmark(page)).toBeVisible();
	});

	test("opens and closes the Share folder form", async ({ page }) => {
		await page.getByRole("button", { name: SHARE_ACTION, exact: true }).click();
		const dialog = dialogPanel(page, SHARE_DIALOG_TITLE);
		await expect(dialog).toBeVisible();
		await expect(
			dialog.getByLabel(SHARE_NAME_LABEL, { exact: true }),
		).toBeEditable();
		await expect(
			dialog.getByLabel(SHARE_NAME_LABEL, { exact: true }),
		).toHaveAttribute("aria-required", "true");
		await expect(dialog.getByRole("textbox").nth(1)).toBeEditable();
		await expect(
			dialog.getByRole("button", { name: SHARE_SUBMIT, exact: true }),
		).toBeVisible();
		await dialog.getByRole("button", { name: "Cancel" }).click();
		await expect(
			page.getByRole("heading", { name: SHARE_DIALOG_TITLE }),
		).toBeHidden();
	});

	test("opens and closes the Add from link form", async ({ page }) => {
		await page.getByRole("button", { name: JOIN_ACTION, exact: true }).click();
		const dialog = dialogPanel(page, JOIN_DIALOG_TITLE);
		await expect(dialog).toBeVisible();
		await expect(dialog.getByLabel(JOIN_LINK_LABEL)).toBeEditable();
		await expect(
			dialog.getByRole("button", { name: JOIN_SUBMIT, exact: true }),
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
			name: new RegExp(`^(${THEME_TO_DARK}|${THEME_TO_LIGHT})$`),
		});
		const initial = (await html.getAttribute("data-theme")) ?? "light";
		const next = initial === "dark" ? "light" : "dark";

		await expect(toggle).toHaveAccessibleName(
			next === "dark" ? THEME_TO_DARK : THEME_TO_LIGHT,
		);
		await toggle.click();
		await expect(html).toHaveAttribute("data-theme", next);
		await expect(toggle).toHaveAccessibleName(
			initial === "dark" ? THEME_TO_DARK : THEME_TO_LIGHT,
		);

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
			name: SHARE_SUBMIT,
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

	// Spec: specs/ui-components.md § "Boot Sequence" [UISHELL-003]
	test("mobile: the drawer opens and navigates while the app is still checking", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only drawer behaviour");
		let nodeInfoRequests = 0;
		await page.route("**/api/nodeInfo", async (route) => {
			nodeInfoRequests += 1;
			if (nodeInfoRequests === 1) {
				await route.fulfill({ json: { ok: true } });
				return;
			}
			await new Promise((resolve) => {
				setTimeout(resolve, 30_000);
			});
			await route.fulfill({ json: { ok: true } }).catch(() => {});
		});
		await page.reload({ waitUntil: "domcontentloaded" });
		await expect(TABS[0].landmark(page)).toBeVisible();
		await expect(page.locator("main p").first()).toContainText("Sprawdzanie…");
		const menu = page.getByRole("button", { name: /^(open )?menu$/i });
		await menu.click();
		await expect(menu).toHaveAttribute("aria-expanded", "true");
		for (const tab of TABS) {
			const item = navItem(page, tab.label);
			await expect(item, `${tab.label} visible in the drawer`).toBeVisible();
			await expect(item, `${tab.label} clickable`).toBeEnabled();
		}
		await navItem(page, LOCATIONS_TAB_LABEL).click();
		await expect(TABS[5].landmark(page)).toBeVisible();
	});

	test("invite meta shows honest single-use state and status (finding 11)", async ({
		page,
	}) => {
		await page.route("**/api/sharesList", (route) =>
			route.fulfill({
				json: [
					{
						id: "share1",
						name: "My Folder",
						capability: "Write",
						createdAt: null,
						rootPath: null,
					},
				],
			}),
		);
		await page.route("**/api/tickets/issued", (route) =>
			route.fulfill({
				json: [
					{
						id: "t-single",
						shareId: "share1",
						mode: "Read",
						ticket: "docsingle00000000",
						status: "claimed",
						createdAt: "2024-01-15T10:30:00Z",
						expiresAt: null,
						useCount: 5,
						constraints: [{ type: "max_uses", max: 1 }],
						constraintsLabel: "single-use",
					},
					{
						id: "t-limited",
						shareId: "share1",
						mode: "Write",
						ticket: "doclimited0000000",
						status: "pending",
						createdAt: "2024-01-15T10:30:00Z",
						expiresAt: null,
						useCount: 2,
						constraints: [{ type: "max_uses", max: 5 }],
						constraintsLabel: "max 5 uses",
					},
				],
			}),
		);
		await page.reload({ waitUntil: "domcontentloaded" });
		await goToTab(page, TABS[2].label);

		const rows = page.locator(".ticket-row");
		await expect(rows).toHaveCount(2);

		const singleUse = rows.first();
		await expect(singleUse).toContainText("Single-use");
		await expect(singleUse).not.toContainText(/Uses:\s*[2-9]/);
		await expect(singleUse).toContainText(LINKS_STATUS_WORDS[1]);

		const limited = rows.nth(1);
		await expect(limited).toContainText("max 5 uses");
		await expect(limited).toContainText(LINKS_STATUS_WORDS[0]);

		const meta = (await rows.first().textContent()) ?? "";
		expect(
			LINKS_STATUS_WORDS.some((word) => meta.includes(word)),
			`status word from the fixed vocabulary in ${meta}`,
		).toBe(true);
	});

	test("locations list only directories and hide device paths behind details (finding 8)", async ({
		page,
	}) => {
		await page.route("**/api/mounts", (route) =>
			route.fulfill({ json: MOUNTS_WITH_FILE_BINDS }),
		);
		await page.reload({ waitUntil: "domcontentloaded" });
		await goToTab(page, LOCATIONS_TAB_LABEL);

		const workspace = page.getByRole("main");
		await expect(workspace.getByText("/srv/data")).toBeVisible();
		await expect(workspace.getByText("/etc/hostname")).toHaveCount(0);
		await expect(workspace.getByText("/etc/hosts")).toHaveCount(0);
		await expect(workspace.getByText("/etc/resolv.conf")).toHaveCount(0);

		const tech = workspace.locator("details", {
			hasText: "/dev/mapper/vg-data · ext4",
		});
		await expect(tech).toHaveCount(1);
		await expect(tech.locator("p")).toBeHidden();
		await tech.locator("summary").click();
		await expect(tech.locator("p")).toBeVisible();
	});
});

test.describe("Boot shell (deploy-gated: fails on hosts running a bundle older than this fix)", () => {
	// Spec: specs/ui-components.md § "Boot Sequence" [UISHELL-001, UISHELL-002]
	// Spec: specs/ui-components.md § "Header and Navigation Source" [UISHELL-005]
	test("mobile: the drawer nav renders before the startup probe resolves", async ({
		page,
	}, info) => {
		test.info().annotations.push({ type: "deploy-gated" });
		test.skip(info.project.name !== "mobile", "mobile-only drawer behaviour");
		await page.route("**/api/nodeInfo", () => new Promise(() => {}));
		await page.goto("/", { waitUntil: "domcontentloaded" });
		const menu = page.getByRole("button", { name: /^(open )?menu$/i });
		await expect(menu).toBeVisible({ timeout: 10_000 });
		await menu.click();
		await expect(menu).toHaveAttribute("aria-expanded", "true");
		for (const tab of TABS) {
			const item = navItem(page, tab.label);
			await expect(item, `${tab.label} visible in the drawer`).toBeVisible();
			await expect(item, `${tab.label} deferred but present`).toBeDisabled();
		}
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
		const measure = async (state: string) => {
			const undersized = await page.evaluate((min) => {
				return [
					...document.querySelectorAll<HTMLElement>(
						"button, a[href], input, textarea, select, summary",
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
			return undersized.map((t) => `${state}: ${t.name} ${t.w}x${t.h}`);
		};
		const problems = [...(await measure("overview"))];
		await goToTab(page, LOCATIONS_TAB_LABEL);
		problems.push(...(await measure("locations")));
		await page.getByRole("button", { name: SHARE_ACTION, exact: true }).click();
		await expect(
			page.getByRole("dialog", { name: SHARE_DIALOG_TITLE }),
		).toBeVisible();
		problems.push(...(await measure("share dialog")));
		await page.keyboard.press("Escape");
		expect(problems).toEqual([]);
	});

	test("no developer preview copy in the Join form (finding 7)", async ({
		page,
	}) => {
		await page.getByRole("button", { name: JOIN_ACTION, exact: true }).click();
		const dialog = page.getByRole("dialog", { name: JOIN_DIALOG_TITLE });
		await expect(dialog).toBeVisible();
		await expect(dialog.getByText(/preview/i)).toHaveCount(0);
		await expect(dialog.getByText(/introspection/i)).toHaveCount(0);
		await expect(dialog.getByText(/planned/i)).toHaveCount(0);
		await page.keyboard.press("Escape");
	});

	test("Share and Join flows use one label family (finding 9)", async ({
		page,
	}) => {
		await page.getByRole("button", { name: SHARE_ACTION, exact: true }).click();
		await expect(
			page.getByRole("heading", { name: SHARE_DIALOG_TITLE }),
		).toBeVisible();
		await expect(
			page.getByRole("button", { name: SHARE_SUBMIT, exact: true }),
		).toBeVisible();
		await page.keyboard.press("Escape");

		await page.getByRole("button", { name: JOIN_ACTION, exact: true }).click();
		await expect(
			page.getByRole("heading", { name: JOIN_DIALOG_TITLE }),
		).toBeVisible();
		await expect(
			page.getByRole("button", { name: JOIN_SUBMIT, exact: true }),
		).toBeVisible();
		await page.keyboard.press("Escape");
	});

	test("folder suggestions list only directories (finding 8)", async ({
		page,
	}) => {
		await page.route("**/api/mounts", (route) =>
			route.fulfill({ json: MOUNTS_WITH_FILE_BINDS }),
		);
		await page.reload({ waitUntil: "domcontentloaded" });

		await page.getByRole("button", { name: SHARE_ACTION, exact: true }).click();
		const dialog = page.getByRole("dialog", { name: SHARE_DIALOG_TITLE });
		await expect(dialog).toBeVisible();
		await expect(
			dialog.getByRole("button", { name: "data", exact: true }),
		).toBeVisible();
		await expect(
			dialog.getByRole("button", { name: "hostname", exact: true }),
		).toHaveCount(0);
		await expect(
			dialog.getByRole("button", { name: "hosts", exact: true }),
		).toHaveCount(0);
		await expect(
			dialog.getByRole("button", { name: "resolv.conf", exact: true }),
		).toHaveCount(0);
		await page.keyboard.press("Escape");

		await page.getByRole("button", { name: JOIN_ACTION, exact: true }).click();
		const joinDialog = page.getByRole("dialog", { name: JOIN_DIALOG_TITLE });
		await expect(joinDialog).toBeVisible();
		await expect(
			joinDialog.getByRole("button", { name: "data", exact: true }),
		).toBeVisible();
		await expect(
			joinDialog.getByRole("button", { name: "hostname", exact: true }),
		).toHaveCount(0);
		await expect(
			joinDialog.getByRole("button", { name: "hosts", exact: true }),
		).toHaveCount(0);
		await expect(
			joinDialog.getByRole("button", { name: "resolv.conf", exact: true }),
		).toHaveCount(0);
		await page.keyboard.press("Escape");
	});

	test("desktop: activity is a right rail beside capped-width content (finding 10)", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "desktop", "desktop-only layout check");
		const content = page.locator("main > section");
		const rail = page.getByTestId("ActivityRail");
		const card = page.getByTestId("ActivityCard");
		await expect(rail).toBeVisible();
		await expect(card).toBeHidden();

		const contentBox = (await content.boundingBox())!;
		const railBox = (await rail.boundingBox())!;
		expect(contentBox.width).toBeLessThanOrEqual(960 + 2);
		expect(contentBox.width).toBeGreaterThan(railBox.width);
		expect(railBox.x).toBeGreaterThanOrEqual(
			contentBox.x + contentBox.width - 2,
		);

		await page.setViewportSize({ width: 1600, height: 900 });
		const wideBox = (await content.boundingBox())!;
		expect(wideBox.width).toBeLessThanOrEqual(960 + 2);

		await page.setViewportSize({ width: 1280, height: 900 });
		await goToTab(page, TABS[1].label);
		await expect(rail).toBeVisible();
	});

	test("mobile: activity is a card at the end of Overview only (finding 10)", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only layout check");
		const rail = page.getByTestId("ActivityRail");
		const card = page.getByTestId("ActivityCard");
		await expect(rail).toBeHidden();
		await expect(card).toBeVisible();

		const cardBox = (await card.boundingBox())!;
		const deviceBox = (await page.locator("main details").boundingBox())!;
		expect(cardBox.y).toBeGreaterThanOrEqual(
			deviceBox.y + deviceBox.height - 2,
		);

		await goToTab(page, TABS[1].label);
		await expect(card).toBeHidden();
	});
});
