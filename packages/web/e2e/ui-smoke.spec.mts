import {
	test as base,
	expect,
	type Locator,
	type Page,
} from "@playwright/test";
import { mockedPayload } from "./api-mocks.mts";
import { t, tf } from "../src/client/i18n/index.mts";

type Tab = { label: string; landmark: (page: Page) => Locator };

// Visible copy comes from the active dictionary, so a translation change moves
// the assertions with it instead of leaving English literals behind.
const TABS: Tab[] = [
	{
		label: t("nav.overview"),
		landmark: (p) => p.getByRole("heading", { name: t("device.this") }),
	},
	{
		label: t("nav.folders"),
		landmark: (p) =>
			p
				.getByText(t("list.emptyTitle"))
				.or(p.getByRole("button", { name: t("folder.details") }))
				.first(),
	},
	{
		label: t("nav.links"),
		landmark: (p) => p.getByRole("heading", { name: t("links.title") }),
	},
	{
		label: t("nav.shared"),
		landmark: (p) =>
			p.getByRole("heading", { name: t("nav.shared"), exact: true }),
	},
	{
		label: t("nav.people"),
		landmark: (p) =>
			p.getByRole("heading", { name: t("nav.people"), exact: true }),
	},
	{
		label: t("nav.network"),
		landmark: (p) => p.getByTestId("NetworkView"),
	},
	{
		label: t("nav.settings"),
		landmark: (p) =>
			p.getByRole("heading", { name: t("settings.locations"), exact: true }),
	},
];

const SHARE_ACTION = t("action.shareFolder");
const SHARE_DIALOG_TITLE = t("share.title");
const SHARE_SUBMIT = t("share.submit");
const SHARE_NAME_LABEL = t("field.name");
const JOIN_ACTION = t("action.addFromLink");
const JOIN_DIALOG_TITLE = t("join.title");
const JOIN_SUBMIT = t("join.submit");
const JOIN_LINK_LABEL = t("field.inviteLink");
const LINKS_STATUS_WORDS = [
	t("links.status.active"),
	t("links.status.used"),
	t("links.status.off"),
];
const LOCATIONS_TAB_LABEL = t("settings.locations");
const PRIMARY_ADD_ACTION = t("action.add");
const CANCEL_ACTION = t("action.cancel");
const DIALOG_CLOSE = t("a11y.close");
const SHOW_DETAILS = t("folder.details");
const COPY_ID = t("details.copyId");
const ROOT_LABEL = t("card.root");
const SINGLE_USE_LABEL = t("reuse.single");
const MAX_USES_LABEL = tf("links.policy.maxUses", { max: 5 });
const MENU_TRIGGER = t("app.menu");

// specs/ui-components.md fixes these two accessible names verbatim
// ([NAVDRAW-005] scrim, [NAVDRAW-007] nav landmark): they are the spec's
// contract, not product copy, so they stay as written.
const NAV_LANDMARK = "Main navigation";
const CLOSE_MENU = "Close menu";

function escapeRegExp(value: string): string {
	return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

const USES_ABOVE_ONE = new RegExp(`${escapeRegExp(t("links.uses"))}\\s*[2-9]`);

// A mounts payload as the container image ships it: real folder mounts plus
// the system-file bind mounts that must never be offered as destinations.
// `isDirectory` comes from the target's filesystem entry, not from its name.
const MOUNTS_WITH_FILE_BINDS = [
	{
		source: "/dev/mapper/vg-root",
		target: "/",
		fsType: "ext4",
		isReadOnly: false,
		isDirectory: true,
	},
	{
		source: "/dev/sda1",
		target: "/home",
		fsType: "ext4",
		isReadOnly: false,
		isDirectory: true,
	},
	{
		source: "/dev/mapper/vg-data",
		target: "/srv/data",
		fsType: "ext4",
		isReadOnly: false,
		isDirectory: true,
	},
	{
		source: "/dev/mapper/vg-root",
		target: "/etc/hostname",
		fsType: "ext4",
		isReadOnly: false,
		isDirectory: false,
	},
	{
		source: "/dev/mapper/vg-root",
		target: "/etc/hosts",
		fsType: "ext4",
		isReadOnly: false,
		isDirectory: false,
	},
	{
		source: "/dev/mapper/vg-root",
		target: "/etc/resolv.conf",
		fsType: "ext4",
		isReadOnly: false,
		isDirectory: false,
	},
];
const NODE_ID =
	"b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1";
const NODE_INFO = {
	nodeId: NODE_ID,
	nodeAddr: { nodeId: NODE_ID, addresses: [], relayUrl: null },
	activeWatchers: 0,
	whitelistedPeers: 0,
	// The stamp a build compiled without KINHIVE_BUILD_SHA reports.
	build: { version: "0.1.0", commit: "dev" },
};
const THEME_TO_DARK = t("theme.toDark");
const THEME_TO_LIGHT = t("theme.toLight");
const MIN_TOUCH_TARGET_PX = 44;
const MIN_FINE_POINTER_TARGET_PX = 40;
const SHARE_ID =
	"c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2";
const LONG_SHARE_ID =
	"a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
const LONG_ROOT_PATH =
	"/mnt/nas-volumes/team-shared/projects/2026/very-long-folder-name-that-overflows";
const LONG_LINK_TOKEN =
	"kinhive10123456789abcdef0123456789abcdef0123456789abcdef0123456789";

const test = base.extend<{ slowEdge: void; consoleErrors: string[] }>({
	// UI_BUNDLE_DELAY_MS throttles the app bundle fetch and
	// UI_STARTUP_PROBE_DELAY_MS the startup auth probe, reproducing a slow
	// edge's boot ordering (boot shell up while the first clicks run).
	slowEdge: [
		async ({ page }, use) => {
			const bundleMs = Number(process.env.UI_BUNDLE_DELAY_MS ?? "0");
			const probeMs = Number(process.env.UI_STARTUP_PROBE_DELAY_MS ?? "0");
			if (bundleMs > 0) {
				await page.route("**/dist/main.js", async (route) => {
					await new Promise((resolve) => setTimeout(resolve, bundleMs));
					await route.continue();
				});
			}
			if (probeMs > 0) {
				await page.route("**/api/nodeInfo", async (route) => {
					await new Promise((resolve) => setTimeout(resolve, probeMs));
					await route.continue();
				});
			}
			await use();
		},
		{ auto: true },
	],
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
			// A scenario that deliberately makes the API unreachable expects the
			// browser's own resource error; it opts in before navigating
			// (allowApiTransportErrors). Everything else still fails the run.
			const allowTransport = await page
				.evaluate(
					() =>
						(window as unknown as { __allowApiTransportErrors?: boolean })
							.__allowApiTransportErrors === true,
				)
				.catch(() => false);
			const unexpected = allowTransport
				? errors.filter(
						(error) => !error.startsWith("console: Failed to load resource"),
					)
				: errors;
			expect(
				unexpected,
				"no console/page/API errors during the scenario",
			).toEqual([]);
		},
		{ auto: true },
	],
});

/**
 * Opt a scenario in to the browser's own "Failed to load resource" console
 * error, for the one case where an unreachable API is the behaviour under test.
 */
async function allowApiTransportErrors(page: Page) {
	await page.addInitScript(() => {
		(
			window as unknown as { __allowApiTransportErrors?: boolean }
		).__allowApiTransportErrors = true;
	});
}

/** Wait until the home page has rendered its first data-backed state. */
async function expectHomeData(page: Page) {
	await expect(
		page.getByTestId("HomeFolderList").or(page.getByTestId("FreshNode")),
	).toBeVisible({ timeout: 15_000 });
}

function navItem(page: Page, label: string): Locator {
	return page
		.getByRole("button", { name: label, exact: true })
		.or(page.getByRole("link", { name: label, exact: true }))
		.first();
}

async function openNavIfCollapsed(page: Page, label: string = TABS[0].label) {
	const menu = page.getByRole("button", { name: MENU_TRIGGER, exact: true });
	const item = navItem(page, label);
	await expect(menu.or(item).first()).toBeVisible({
		timeout: 15_000,
	});
	const hasDrawer = await menu.isVisible();
	for (let attempt = 0; attempt < 3; attempt += 1) {
		const drawerOpen =
			!hasDrawer || (await menu.getAttribute("aria-expanded")) === "true";
		if (drawerOpen && (await item.isVisible().catch(() => false))) break;
		if (hasDrawer) {
			await menu.click({ timeout: 5_000 }).catch(() => {});
		}
		await expect(item, `${label} nav item visible`)
			.toBeVisible({ timeout: 2_000 })
			.catch(() => {});
	}
	await expect(item, `${label} nav item visible`).toBeVisible({
		timeout: 15_000,
	});
	await expect(item, `${label} nav item enabled`).toBeEnabled();
	if (hasDrawer) {
		await expect(menu).toHaveAttribute("aria-expanded", "true");
	}
}

async function goToTab(page: Page, label: string) {
	await openNavIfCollapsed(page, label);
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

// Below `lg` the primary actions live behind the add sheet; at desktop widths
// the header carries them inline
// (specs/ui-components.md § "Primary Action Entry Point" [PRIMACT-001]).
async function clickPrimaryAction(page: Page, name: string) {
	// Scoped to the header: the Overview's fresh-node block carries the same two
	// labels, so an unscoped lookup matches two buttons.
	const headerTrigger = page
		.locator("header")
		.getByRole("button", { name, exact: true });
	if (await headerTrigger.isVisible().catch(() => false)) {
		await headerTrigger.click();
		return;
	}
	await page
		.getByRole("button", { name: PRIMARY_ADD_ACTION, exact: true })
		.click();
	// The sheet is the only surface carrying these two labels while it is open;
	// the Overview's fresh-node block sits behind it in `main`.
	await page
		.locator("#primary-actions-sheet")
		.getByRole("button", { name, exact: true })
		.click();
}

async function expectPrimaryActionFocused(page: Page, name: string) {
	const headerTrigger = page
		.locator("header")
		.getByRole("button", { name, exact: true });
	if (await headerTrigger.isVisible().catch(() => false)) {
		await expect(headerTrigger).toBeFocused();
		return;
	}
	await expect(
		page.getByRole("button", { name: PRIMARY_ADD_ACTION, exact: true }),
	).toBeFocused();
}

async function stubClipboard(page: Page) {
	await page.addInitScript(() => {
		Object.defineProperty(navigator, "clipboard", {
			value: {
				writeText: async (text: string) => {
					(window as unknown as { __copied?: string }).__copied = text;
				},
			},
			configurable: true,
		});
	});
	await reloadApp(page);
}

async function copiedText(page: Page): Promise<string | undefined> {
	return page.evaluate(
		() => (window as unknown as { __copied?: string }).__copied,
	);
}

async function routeLongShare(page: Page) {
	await page.route("**/api/sharesList", (route) =>
		route.fulfill({
			json: mockedPayload("sharesList", [
				{
					id: LONG_SHARE_ID,
					name: "NAS Archive",
					capability: "Write",
					createdAt: null,
					rootPath: LONG_ROOT_PATH,
				},
			]),
		}),
	);
	await page.route("**/api/sharePeers**", (route) =>
		route.fulfill({ json: mockedPayload("sharePeers", []) }),
	);
	await page.route("**/api/shareConflicts**", (route) =>
		route.fulfill({ json: mockedPayload("shareConflicts", []) }),
	);
	await page.route("**/api/shareSyncProgress**", (route) =>
		route.fulfill({
			json: mockedPayload("shareSyncProgress", {
				isError: false,
				message: "",
				phase: "completed",
				processedItems: 0,
				shareId: LONG_SHARE_ID,
				totalItems: 0,
				updatedAt: "2024-01-15T10:30:00Z",
			}),
		}),
	);
}

// The boot shell and the app share one header and one navigation source
// (UISHELL-005), so readiness is the app shell's replacement of the boot
// shell: the Status landmark renders only in `App` (UISHELL-004), while the
// boot shell's `main` carries just the checking status.
async function expectAppReady(page: Page) {
	await expect(page).toHaveTitle(/Kinhive/);
	await expect(page.getByRole("heading", { level: 1 })).toBeVisible({
		timeout: 15_000,
	});
	await expect(TABS[0].landmark(page)).toBeVisible({ timeout: 15_000 });
}

async function openApp(page: Page) {
	const response = await page.goto("/", { waitUntil: "domcontentloaded" });
	expect(
		response?.status(),
		"app shell served (basic auth accepted)",
	).toBeLessThan(400);
	await expectAppReady(page);
}

async function reloadApp(page: Page) {
	await page.reload({ waitUntil: "domcontentloaded" });
	await expectAppReady(page);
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

	test("navigates every tab", async ({ page }) => {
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
			page.getByRole("navigation", { name: NAV_LANDMARK }),
		).toBeVisible();
		await expect(
			page.getByRole("button", { name: MENU_TRIGGER, exact: true }),
		).toBeHidden();
	});

	// Spec: specs/ui-components.md § "Drawer Behavior" [NAVDRAW-001, NAVDRAW-003]
	test("mobile: menu button opens the drawer with focus on the current item", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only drawer behaviour");
		const menu = page.getByRole("button", { name: MENU_TRIGGER, exact: true });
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
		const menu = page.getByRole("button", { name: MENU_TRIGGER, exact: true });

		await menu.click();
		await page.keyboard.press("Escape");
		await expect(menu).toHaveAttribute("aria-expanded", "false");
		await expect(menu).toBeFocused();
		await expect(page.locator("main")).not.toHaveAttribute("inert", "");

		await menu.click();
		await page
			.getByRole("button", { name: CLOSE_MENU, exact: true })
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
		await clickPrimaryAction(page, SHARE_ACTION);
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
		await dialog.getByRole("button", { name: CANCEL_ACTION }).click();
		await expect(
			page.getByRole("heading", { name: SHARE_DIALOG_TITLE }),
		).toBeHidden();
	});

	test("opens and closes the Add from link form", async ({ page }) => {
		await clickPrimaryAction(page, JOIN_ACTION);
		const dialog = dialogPanel(page, JOIN_DIALOG_TITLE);
		await expect(dialog).toBeVisible();
		await expect(dialog.getByLabel(JOIN_LINK_LABEL)).toBeEditable();
		await expect(
			dialog.getByRole("button", { name: JOIN_SUBMIT, exact: true }),
		).toBeVisible();
		await dialog.getByRole("button", { name: DIALOG_CLOSE }).click();
		await expect(
			page.getByRole("heading", { name: JOIN_DIALOG_TITLE }),
		).toBeHidden();
		await expectPrimaryActionFocused(page, JOIN_ACTION);
	});

	test("theme toggle flips, persists across reload, and restores", async ({
		page,
	}) => {
		const html = page.locator("html");
		const toggle = page
			.getByRole("button", { name: THEME_TO_DARK, exact: true })
			.or(page.getByRole("button", { name: THEME_TO_LIGHT, exact: true }));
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

		await reloadApp(page);
		await expect(html).toHaveAttribute("data-theme", next);

		await toggle.click();
		await expect(html).toHaveAttribute("data-theme", initial);
	});

	test("mobile: modal fits the viewport as a bottom sheet", async ({
		page,
	}) => {
		await page.setViewportSize({ width: 390, height: 844 });
		await clickPrimaryAction(page, SHARE_ACTION);

		const dialog = page.getByRole("dialog", { name: SHARE_DIALOG_TITLE });
		await expect(dialog).toBeVisible();
		const box = (await dialog.boundingBox())!;
		expect(box.width).toBeLessThanOrEqual(390);
		expect(box.height).toBeLessThanOrEqual(844 * 0.92 + 1);

		await expect(dialog.getByRole("heading")).toHaveCount(1);
		const closeBtn = dialog.getByRole("button", { name: DIALOG_CLOSE });
		await expect(closeBtn).toHaveText("✕");
		const closeBox = (await closeBtn.boundingBox())!;
		expect(closeBox.width).toBeGreaterThanOrEqual(44);
		expect(closeBox.height).toBeGreaterThanOrEqual(44);

		const primary = dialog.getByRole("button", {
			name: SHARE_SUBMIT,
			exact: true,
		});
		const cancel = dialog.getByRole("button", { name: CANCEL_ACTION });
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
		// The startup probe is a bare fetch; the app's API client always sets a
		// JSON content type. Answering the probe boots the app shell, and the
		// stalled data request keeps the UI in its checking state.
		await page.route("**/api/nodeInfo", async (route) => {
			if (!route.request().headers()["content-type"]) {
				await route.fulfill({ json: mockedPayload("nodeInfo", NODE_INFO) });
				return;
			}
			await new Promise((resolve) => {
				setTimeout(resolve, 30_000);
			});
			await route
				.fulfill({ json: mockedPayload("nodeInfo", NODE_INFO) })
				.catch(() => {});
		});
		await reloadApp(page);
		await expect(TABS[0].landmark(page)).toBeVisible();
		await expect(page.locator("main p").first()).toContainText(
			t("overview.checking"),
		);
		const menu = page.getByRole("button", { name: MENU_TRIGGER, exact: true });
		await menu.click();
		await expect(menu).toHaveAttribute("aria-expanded", "true");
		for (const tab of TABS) {
			const item = navItem(page, tab.label);
			await expect(item, `${tab.label} visible in the drawer`).toBeVisible();
			await expect(item, `${tab.label} clickable`).toBeEnabled();
		}
		await navItem(page, LOCATIONS_TAB_LABEL).click();
		await expect(TABS[6].landmark(page)).toBeVisible();
	});

	test("invite meta shows honest single-use state and status (finding 11)", async ({
		page,
	}) => {
		await page.route("**/api/sharesList", (route) =>
			route.fulfill({
				json: mockedPayload("sharesList", [
					{
						id: SHARE_ID,
						name: "My Folder",
						capability: "Write",
						createdAt: null,
						rootPath: null,
					},
				]),
			}),
		);
		// The home page sweeps every folder for peers and conflicts, and the
		// backend rejects a share id that is not a full space id.
		await page.route("**/api/sharePeers**", (route) =>
			route.fulfill({ json: mockedPayload("sharePeers", []) }),
		);
		await page.route("**/api/shareConflicts**", (route) =>
			route.fulfill({ json: mockedPayload("shareConflicts", []) }),
		);
		await page.route("**/api/tickets/issued", (route) =>
			route.fulfill({
				json: mockedPayload("tickets/issued", [
					{
						id: "t-single",
						shareId: SHARE_ID,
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
						shareId: SHARE_ID,
						mode: "Write",
						ticket: "doclimited0000000",
						status: "pending",
						createdAt: "2024-01-15T10:30:00Z",
						expiresAt: null,
						useCount: 2,
						constraints: [{ type: "max_uses", max: 5 }],
						constraintsLabel: "max 5 uses",
					},
				]),
			}),
		);
		await reloadApp(page);
		await goToTab(page, TABS[2].label);

		const rows = page.locator(".ticket-row");
		await expect(rows).toHaveCount(2);

		const singleUse = rows.first();
		await expect(singleUse).toContainText(SINGLE_USE_LABEL);
		await expect(singleUse).not.toContainText(USES_ABOVE_ONE);
		await expect(singleUse).toContainText(LINKS_STATUS_WORDS[1]);

		const limited = rows.nth(1);
		await expect(limited).toContainText(MAX_USES_LABEL);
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
			route.fulfill({
				json: mockedPayload("mounts", MOUNTS_WITH_FILE_BINDS),
			}),
		);
		await reloadApp(page);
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
	// Spec: specs/ui-components.md § "Share Details" [SELTREE-004]
	test("a joined folder's details render the download selection tree with both panes", async ({
		page,
	}) => {
		const joinedId = LONG_SHARE_ID;
		await page.route("**/api/sharesList", (route) =>
			route.fulfill({
				json: mockedPayload("sharesList", [
					{
						id: joinedId,
						name: "Team Archive",
						capability: "Read",
						createdAt: null,
						rootPath: "/home/user/team-archive",
					},
				]),
			}),
		);
		await page.route("**/api/sharePeers**", (route) =>
			route.fulfill({ json: mockedPayload("sharePeers", []) }),
		);
		await page.route("**/api/shareConflicts**", (route) =>
			route.fulfill({ json: mockedPayload("shareConflicts", []) }),
		);
		await page.route("**/api/shareSyncProgress**", (route) =>
			route.fulfill({
				json: mockedPayload("shareSyncProgress", {
					isError: false,
					message: "",
					phase: "completed",
					processedItems: 0,
					shareId: joinedId,
					totalItems: 0,
					updatedAt: "2024-01-15T10:30:00Z",
				}),
			}),
		);
		await page.route("**/api/tickets/issued**", (route) =>
			route.fulfill({ json: mockedPayload("tickets/issued", []) }),
		);
		await page.route("**/api/invites/list**", (route) =>
			route.fulfill({ json: [] }),
		);
		await page.route(`**/api/shares/${joinedId}/selection`, (route) =>
			route.fulfill({
				json: mockedPayload("shareSelection", {
					shareId: joinedId,
					text: "+ photos/\n- photos/raw/\n",
					rules: [
						{
							effect: "include",
							pattern: "photos/",
							matchedPaths: 2,
							overridden: false,
						},
						{
							effect: "exclude",
							pattern: "photos/raw/",
							matchedPaths: 1,
							overridden: false,
						},
					],
					excludedPaths: 2,
					selectedPaths: 2,
					manifest: [
						{
							relativePath: "photos/a.jpg",
							kind: "mirrored",
							selected: true,
							state: "whole",
							rule: "+photos/",
							inherited: true,
							sizeBytes: 2048,
						},
						{
							relativePath: "photos/raw/b.cr3",
							kind: "available",
							selected: false,
							state: "excluded",
							rule: "-photos/raw/",
							inherited: false,
							sizeBytes: 4096,
						},
						{
							relativePath: "notes.txt",
							kind: "available",
							selected: false,
							state: "none",
							rule: null,
							inherited: false,
							sizeBytes: null,
						},
					],
					error: null,
				}),
			}),
		);
		await reloadApp(page);
		await goToTab(page, TABS[1].label);
		await page.getByRole("button", { name: SHOW_DETAILS, exact: true }).click();

		const dialog = page.getByRole("dialog");
		await expect(dialog).toBeVisible();
		await expect(dialog.getByTestId("SelectionTreePanel")).toBeVisible();
		await expect(dialog.getByText(t("selection.title"))).toBeVisible();

		// Both panes are on screen: the publish side never disappears, it states
		// why it cannot be used yet.
		await expect(dialog.getByTestId("SelectionDownloadPane")).toBeVisible();
		const publish = dialog.getByTestId("SelectionPublishPane");
		await expect(publish).toBeVisible();
		await expect(publish).toHaveAttribute("aria-disabled", "true");
		await expect(publish).toContainText(t("selection.publish.disabled"));

		// The three folder states are distinguishable by their labels, not by
		// colour alone.
		const photos = dialog
			.getByTestId("SelectionFolderRow")
			.filter({ hasText: "photos/" })
			.first();
		await expect(photos).toHaveAttribute("data-state", "whole");
		await expect(photos).toContainText(t("selection.folder.whole"));
		const raw = dialog
			.getByTestId("SelectionFolderRow")
			.filter({ hasText: "raw/" })
			.first();
		await expect(raw).toHaveAttribute("data-state", "exception");
		await expect(raw).toContainText(
			tf("selection.folder.exceptionHint", { size: "4.00 KiB" }),
		);
	});
});

// This scenario asserts the deferred boot shell: every nav item is present but
// disabled while the startup probe is unresolved. The shell only mounts while
// no admin token is stored, so it starts from a clean session whatever the
// runner seeds. The behaviour is a product contract (UISHELL-001/002), not a
// property of one bundle: on a build that predates the shell the test fails
// like any other regression test would.
test.describe("Boot shell (deferred nav shell, clean session)", () => {
	test.use({ storageState: { cookies: [], origins: [] } });
	// Spec: specs/ui-components.md § "Boot Sequence" [UISHELL-001, UISHELL-002]
	// Spec: specs/ui-components.md § "Header and Navigation Source" [UISHELL-005]
	test("mobile: the drawer nav renders before the startup probe resolves", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only drawer behaviour");
		// A stalled probe keeps the shell, and its deferred navigation, mounted.
		await page.route("**/api/nodeInfo", () => new Promise(() => {}));
		await page.goto("/", { waitUntil: "domcontentloaded" });
		const menu = page.getByRole("button", { name: MENU_TRIGGER, exact: true });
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
		await clickPrimaryAction(page, SHARE_ACTION);
		await expect(
			page.getByRole("heading", { name: SHARE_DIALOG_TITLE }),
		).toBeVisible();
		await page.keyboard.press("Escape");
		await expect(
			page.getByRole("heading", { name: SHARE_DIALOG_TITLE }),
		).toBeHidden({
			timeout: 2_000,
		});
		await expectPrimaryActionFocused(page, SHARE_ACTION);
	});

	test("form dialogs expose role=dialog with an accessible name", async ({
		page,
	}) => {
		await clickPrimaryAction(page, JOIN_ACTION);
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
		const nav = page.getByRole("navigation", { name: NAV_LANDMARK });
		await expect(nav).toBeVisible();
		await expect(nav.locator('[aria-current="page"]')).toHaveCount(1);
		await expect(nav.locator("button[aria-current='page']")).toHaveCount(1);
	});

	// Spec: specs/ui-components.md § "Tap Targets" [TAP-001]
	test("interactive targets meet the tap contract", async ({ page }, info) => {
		const isMobile = info.project.name === "mobile";
		const minControl = isMobile
			? MIN_TOUCH_TARGET_PX
			: MIN_FINE_POINTER_TARGET_PX;
		const measure = async (state: string) => {
			const undersized = await page.evaluate(
				(mins) => {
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
							const min = el.classList.contains("nav-item")
								? mins.nav
								: mins.control;
							return {
								name,
								w: Math.round(r.width),
								h: Math.round(r.height),
								min,
							};
						})
						.filter((t) => t.w < t.min || t.h < t.min);
				},
				{ nav: MIN_TOUCH_TARGET_PX, control: minControl },
			);
			return undersized.map(
				(t) => `${state}: ${t.name} ${t.w}x${t.h} (min ${t.min})`,
			);
		};
		const problems = [...(await measure("overview"))];
		await goToTab(page, LOCATIONS_TAB_LABEL);
		problems.push(...(await measure("locations")));
		await clickPrimaryAction(page, SHARE_ACTION);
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
		await clickPrimaryAction(page, JOIN_ACTION);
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
		const shareDialog = dialogPanel(page, SHARE_DIALOG_TITLE);
		await clickPrimaryAction(page, SHARE_ACTION);
		await expect(shareDialog).toBeVisible();
		await expect(
			shareDialog.getByRole("button", { name: SHARE_SUBMIT, exact: true }),
		).toBeVisible();
		await page.keyboard.press("Escape");

		const joinDialog = dialogPanel(page, JOIN_DIALOG_TITLE);
		await clickPrimaryAction(page, JOIN_ACTION);
		await expect(joinDialog).toBeVisible();
		await expect(
			joinDialog.getByRole("button", { name: JOIN_SUBMIT, exact: true }),
		).toBeVisible();
		await page.keyboard.press("Escape");
	});

	test("folder suggestions list only directories (finding 8)", async ({
		page,
	}) => {
		await page.route("**/api/mounts", (route) =>
			route.fulfill({
				json: mockedPayload("mounts", MOUNTS_WITH_FILE_BINDS),
			}),
		);
		await reloadApp(page);

		await clickPrimaryAction(page, SHARE_ACTION);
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

		await clickPrimaryAction(page, JOIN_ACTION);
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

	// Spec: specs/ui-components.md § "Header Compactness" [HEADER-001]
	test("the header stays within one 57px row", async ({ page }) => {
		const header = page.locator("header");
		const box = (await header.boundingBox())!;
		expect(
			box.height,
			"header height within the 57px bound",
		).toBeLessThanOrEqual(57);
		const brand = page.getByRole("heading", { level: 1 });
		await expect(brand).toBeVisible();
		const brandBox = (await brand.boundingBox())!;
		expect(brandBox.height, "brand on one line").toBeLessThanOrEqual(40);
		for (const button of await header.locator("button").all()) {
			if (!(await button.isVisible())) continue;
			const buttonBox = (await button.boundingBox())!;
			expect(
				buttonBox.height,
				`no wrapped button label: ${await button.textContent()}`,
			).toBeLessThanOrEqual(44);
		}
	});

	// Spec: specs/ui-components.md § "Share Card Presentation" [CARD-001, CARD-002]
	test("mobile: a long-path share card wraps the path and truncates the share ID", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only layout check");
		await routeLongShare(page);
		await stubClipboard(page);
		await goToTab(page, TABS[1].label);

		const card = page
			.locator(".group")
			.filter({ hasText: "NAS Archive" })
			.first();
		await expect(card).toBeVisible();

		const pathEl = card.locator("p").filter({ hasText: ROOT_LABEL }).first();
		await expect(pathEl).toContainText(LONG_ROOT_PATH.slice(-24));
		const wrap = await pathEl.evaluate((el) => ({
			scroll: el.scrollWidth,
			client: el.clientWidth,
		}));
		expect(wrap.scroll, "root path wraps inside the card").toBeLessThanOrEqual(
			wrap.client + 1,
		);

		const idEl = card.locator("code").first();
		await expect(idEl).toBeVisible();
		await expect(idEl).toContainText("...");
		await expect(card).not.toContainText(LONG_SHARE_ID);

		await card.getByRole("button", { name: COPY_ID, exact: true }).click();
		expect(await copiedText(page), "copy sends the full share ID").toBe(
			LONG_SHARE_ID,
		);

		const overflow = await page.evaluate(
			() =>
				document.documentElement.scrollWidth -
				document.documentElement.clientWidth,
		);
		expect(overflow, "no horizontal overflow").toBeLessThanOrEqual(0);
	});

	// Spec: specs/ui-components.md § "Share Card Presentation" [CARD-003]
	test("the folder details view copies the full folder ID", async ({
		page,
	}) => {
		await routeLongShare(page);
		await stubClipboard(page);
		await goToTab(page, TABS[1].label);
		await page.getByRole("button", { name: SHOW_DETAILS, exact: true }).click();

		const dialog = page.getByRole("dialog");
		await expect(dialog).toBeVisible();
		await expect(dialog.getByText(LONG_SHARE_ID)).toBeVisible();
		await dialog.getByRole("button", { name: COPY_ID, exact: true }).click();
		expect(await copiedText(page), "copy sends the full folder ID").toBe(
			LONG_SHARE_ID,
		);
	});

	// Spec: specs/ui-components.md § "Share Card Presentation" [CARD-004]
	test("mobile: compact rows truncate IDs with an ellipsis", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only layout check");
		await page.route("**/api/tickets/issued", (route) =>
			route.fulfill({
				json: mockedPayload("tickets/issued", [
					{
						id: "t-1",
						shareId: "share1",
						mode: "Read",
						ticket: LONG_LINK_TOKEN,
						status: "pending",
						createdAt: "2024-01-15T10:30:00Z",
						expiresAt: null,
						useCount: 0,
						constraints: [],
						constraintsLabel: "",
					},
				]),
			}),
		);
		await reloadApp(page);
		await goToTab(page, TABS[2].label);

		const row = page.locator(".ticket-row").first();
		await expect(row).toBeVisible();
		await expect(row).toContainText("…");
		await expect(row).not.toContainText(LONG_LINK_TOKEN);
		const rowBox = await row.evaluate((el) => ({
			scroll: el.scrollWidth,
			client: el.clientWidth,
		}));
		expect(rowBox.scroll, "row ID truncated, no overflow").toBeLessThanOrEqual(
			rowBox.client + 1,
		);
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

		// Both rects come from one evaluate: the Overview's data-backed
		// sections grow while the queries settle, so separate boundingBox()
		// reads can straddle a render and compare two different layouts.
		const sample = () =>
			page.evaluate(() => {
				const cardEl = document.querySelector('[data-testid="ActivityCard"]')!;
				const detailsEl = document.querySelector("main details")!;
				const cardRect = cardEl.getBoundingClientRect();
				const detailsRect = detailsEl.getBoundingClientRect();
				return {
					cardY: cardRect.y,
					detailsBottom: detailsRect.y + detailsRect.height,
					detailsPrecedesCard: Boolean(
						detailsEl.compareDocumentPosition(cardEl) &
						Node.DOCUMENT_POSITION_FOLLOWING,
					),
					cardClosesColumn: cardEl.parentElement?.lastElementChild === cardEl,
				};
			});

		// Measure the settled layout, not a mid-render frame: two identical
		// samples in a row mean the data-backed sections stopped growing.
		await expect
			.poll(
				async () => {
					const first = await sample();
					await page.waitForTimeout(300);
					return JSON.stringify(first) === JSON.stringify(await sample());
				},
				{ message: "Overview layout settled", timeout: 15_000 },
			)
			.toBe(true);

		const geometry = await sample();
		expect(
			geometry.detailsPrecedesCard,
			"device section precedes the activity card in the DOM",
		).toBe(true);
		expect(
			geometry.cardClosesColumn,
			"activity card closes the Overview column",
		).toBe(true);
		expect(geometry.cardY).toBeGreaterThanOrEqual(geometry.detailsBottom - 2);

		await goToTab(page, TABS[1].label);
		await expect(card).toBeHidden();
	});
});

// The home page's phase-1 surface: the attention queue, the per-row swarm chip
// and the empty/degraded states. Every scenario stubs the endpoints the home
// page polls so the assertions describe the UI, not the seeded node.
// Spec: specs/ui-components.md § "Attention Queue" [ATTN-001, ATTN-002, ATTN-003, ATTN-005]
test.describe("Home page attention queue and swarm chip", () => {
	const ATTENTION = t("attention.title");
	const NETWORK_LABEL = t("overview.network");
	const FRESH_TITLE = t("overview.freshTitle");
	const NO_DEVICES = t("overview.noDevices");

	function share(id: string, name: string) {
		return {
			id,
			name,
			capability: "Write" as const,
			createdAt: null,
			rootPath: null,
		};
	}

	async function stubHome(
		page: Page,
		options: {
			shares: ReturnType<typeof share>[];
			conflicts?: Record<string, unknown[]>;
			progress?: Record<string, unknown>;
			peers?: Record<string, unknown[]>;
			issued?: unknown[];
		},
	) {
		await page.route("**/api/sharesList", (route) =>
			route.fulfill({ json: mockedPayload("sharesList", options.shares) }),
		);
		await page.route("**/api/shareConflicts**", (route) => {
			const url = new URL(route.request().url());
			const shareId = url.searchParams.get("shareId") ?? "";
			return route.fulfill({
				json: mockedPayload(
					"shareConflicts",
					(options.conflicts?.[shareId] ?? []) as never,
				),
			});
		});
		await page.route("**/api/sharePeers**", (route) => {
			const url = new URL(route.request().url());
			const shareId = url.searchParams.get("shareId") ?? "";
			return route.fulfill({
				json: mockedPayload(
					"sharePeers",
					(options.peers?.[shareId] ?? []) as never,
				),
			});
		});
		await page.route("**/api/shareSyncProgress**", (route) => {
			const url = new URL(route.request().url());
			const shareId = url.searchParams.get("shareId") ?? "";
			const progress = options.progress?.[shareId];
			if (!progress) {
				return route.fulfill({ status: 404, body: "no progress" });
			}
			return route.fulfill({
				json: mockedPayload("shareSyncProgress", progress as never),
			});
		});
		await page.route("**/api/tickets/issued", (route) =>
			route.fulfill({
				json: mockedPayload("tickets/issued", (options.issued ?? []) as never),
			}),
		);
		await page.route("**/api/tickets/joined", (route) =>
			route.fulfill({ json: mockedPayload("tickets/joined", []) }),
		);
		await page.route("**/api/activity", (route) =>
			route.fulfill({ json: mockedPayload("activity", []) }),
		);
		await page.route("**/api/peers", (route) =>
			route.fulfill({ json: mockedPayload("peers", []) }),
		);
	}

	test("the attention queue reports a conflict on a folder that is not in the top three", async ({
		page,
	}) => {
		const shares = [
			share("s1", "Alpha"),
			share("s2", "Beta"),
			share("s3", "Gamma"),
			share("s4", "Delta"),
			share("s5", "Epsilon"),
		];
		await stubHome(page, {
			shares,
			conflicts: {
				s5: [
					{
						shareId: "s5",
						relativePath: "blocked.txt",
						kind: "incoming_shared_path_blocked",
						details: "path already exists",
						createdAt: "2026-11-13T09:00:00Z",
						updatedAt: "2026-11-13T09:00:00Z",
					},
				],
			},
		});
		await openApp(page);
		await expectHomeData(page);

		const queue = page.getByTestId("AttentionQueue");
		// The queue is populated by the slow tier's folder sweep, so the row is
		// what to wait for — the container only appears once there is a row.
		await expect(queue).toBeVisible({ timeout: 20_000 });
		await expect(queue).toContainText(ATTENTION);
		await expect(queue).toContainText("Epsilon");
		await expect(queue).toContainText(`1 ${t("conflict.one")}`);
		// The folder is not one of the three rendered rows, so the row proves the
		// queue is not limited to what the list shows.
		await expect(page.getByTestId("HomeFolderList")).not.toContainText(
			"Epsilon",
		);
	});

	test("the attention queue is absent when nothing needs attention", async ({
		page,
	}) => {
		await stubHome(page, {
			shares: [share("s1", "Alpha")],
			peers: {
				s1: [
					{
						peerId: "peer-a",
						capability: "Read",
						connectionPath: "direct",
						syncState: "completed",
						transferDirection: "upload",
					},
				],
			},
		});
		await openApp(page);

		await expectHomeData(page);
		await expect(page.getByTestId("AttentionQueue")).toHaveCount(0);
		await expect(page.getByRole("main")).not.toContainText(ATTENTION);
	});

	test("the swarm chip states the folder's devices without relying on colour", async ({
		page,
	}) => {
		await stubHome(page, {
			shares: [share("s1", "Alpha")],
			peers: {
				s1: [
					{
						peerId: "peer-a",
						capability: "Read",
						connectionPath: "direct",
						syncState: "completed",
						transferDirection: "upload",
					},
					{
						peerId: "peer-b",
						capability: "Read",
						connectionPath: "unknown",
						syncState: "idle",
						transferDirection: "idle",
					},
				],
			},
		});
		await openApp(page);

		await expectHomeData(page);
		const chip = page.getByTestId("SwarmChip").first();
		await expect(chip).toBeVisible();
		await expect(chip).toContainText("●○");
		const label = await chip.getAttribute("aria-label");
		expect(label).toContain("Alpha");
		expect(label).toContain(t("dir.upload"));
		expect(label).toContain(t("conn.direct"));
	});

	test("the home page stays under the request budget and stops polling while hidden", async ({
		page,
	}) => {
		const shares = Array.from({ length: 20 }, (_, index) =>
			share(`s${index}`, `Folder ${index}`),
		);
		await stubHome(page, { shares });
		await openApp(page);
		await expectHomeData(page);

		// Count every API request over a 6 s window with the tab visible, then
		// over the same window with the tab hidden.
		const countRequests = async (ms: number) => {
			let count = 0;
			const listener = (request: { url: () => string }) => {
				if (request.url().includes("/api/")) count += 1;
			};
			page.on("request", listener);
			await page.waitForTimeout(ms);
			page.off("request", listener);
			return count;
		};

		const visible = await countRequests(6_000);
		expect(visible / 6, `visible request rate ${visible}/6s`).toBeLessThan(3);

		await page.evaluate(() => {
			Object.defineProperty(document, "visibilityState", {
				value: "hidden",
				configurable: true,
			});
			document.dispatchEvent(new Event("visibilitychange"));
		});
		const hidden = await countRequests(6_000);
		expect(hidden, `requests while hidden: ${hidden}`).toBeLessThanOrEqual(1);
	});

	test("the network view is one click from the health line and shows no throughput column", async ({
		page,
	}, info) => {
		await stubHome(page, {
			shares: [share("s1", "Alpha")],
			peers: {
				s1: [
					{
						peerId: "peer-a",
						capability: "Read",
						connectionPath: "direct",
						syncState: "completed",
						transferDirection: "upload",
					},
				],
			},
		});
		await openApp(page);

		await expectHomeData(page);
		await page
			.getByRole("button", { name: NETWORK_LABEL, exact: true })
			.click();

		// The table is the desktop layout; below `md` the same fields render as a
		// list, so each project asserts the surface it actually shows.
		const surface =
			info.project.name === "desktop"
				? page.getByTestId("NetworkTable")
				: page.getByTestId("NetworkList");
		await expect(surface).toBeVisible();
		await expect(surface).toContainText("Alpha", { timeout: 20_000 });
		const text =
			info.project.name === "desktop"
				? ((await surface.textContent()) ?? "")
				: ((await surface.textContent()) ?? "");
		if (info.project.name === "desktop") {
			expect(text).toContain(t("network.folder"));
			expect(text).toContain(t("network.lastActivity"));
		}
		// Both layouts name the folder, its role and its last activity, and
		// neither carries a byte or rate column.
		expect(text).toContain("Alpha");
		expect(text).toContain(t("network.role.owner"));
		expect(text).toContain(t("network.noActivity"));
		for (const banned of ["B/s", "MB/s", "Prędkość", "throughput"]) {
			expect(text).not.toContain(banned);
		}
	});

	test("a fresh node offers the two primary actions instead of an empty list", async ({
		page,
	}) => {
		await stubHome(page, { shares: [] });
		await openApp(page);

		await expectHomeData(page);
		await expect(page.getByTestId("FreshNode")).toBeVisible();
		await expect(page.getByTestId("FreshNode")).toContainText(FRESH_TITLE);
		await expect(
			page
				.getByTestId("FreshNode")
				.getByRole("button", { name: t("action.shareFolder") }),
		).toBeVisible();
		await expect(
			page
				.getByTestId("FreshNode")
				.getByRole("button", { name: t("action.addFromLink") }),
		).toBeVisible();
	});

	test("a node with folders and no devices says so", async ({ page }) => {
		await stubHome(page, { shares: [share("s1", "Alpha")] });
		await openApp(page);

		await expectHomeData(page);
		await expect(page.getByTestId("NoDevicesBanner")).toBeVisible();
		await expect(page.getByTestId("NoDevicesBanner")).toContainText(NO_DEVICES);
	});

	test("an unreachable node shows the degraded banner with the last known time", async ({
		page,
	}) => {
		await allowApiTransportErrors(page);
		await stubHome(page, { shares: [share("s1", "Alpha")] });
		await openApp(page);
		await expectHomeData(page);

		// Break the node poll after the first successful one; the banner appears on
		// the next fast tick.
		await page.route("**/api/nodeInfo", (route) =>
			route.fulfill({ status: 404, body: "gone" }),
		);

		const banner = page.getByTestId("DegradedBanner");
		await expect(banner).toBeVisible({ timeout: 20_000 });
		// The banner's static prefix, i.e. everything before the timestamp.
		const prefix = tf("degraded.banner", { time: "\u0000" })
			.split("\u0000")[0]
			.trim();
		await expect(banner).toContainText(prefix);
	});

	test("mobile: the queue, the chip and the network list fit 390px", async ({
		page,
	}, info) => {
		test.skip(info.project.name !== "mobile", "mobile-only layout check");
		await stubHome(page, {
			shares: [
				share("s1", "Alpha"),
				share("s2", "Beta"),
				share("s3", "Gamma"),
				share("s4", "Delta"),
			],
			conflicts: {
				s4: [
					{
						shareId: "s4",
						relativePath:
							"a-very-long-relative-path-that-would-overflow-the-row.txt",
						kind: "file_system_apply_error",
						details: "write failed on a path with a long name",
						createdAt: "2026-11-13T09:00:00Z",
						updatedAt: "2026-11-13T09:00:00Z",
					},
				],
			},
		});
		await openApp(page);
		await expectHomeData(page);
		await expect(page.getByTestId("AttentionQueue")).toBeVisible({
			timeout: 20_000,
		});

		const overflow = await page.evaluate(
			() =>
				document.documentElement.scrollWidth -
				document.documentElement.clientWidth,
		);
		expect(
			overflow,
			"no horizontal overflow on the home page",
		).toBeLessThanOrEqual(0);

		await expectHomeData(page);
		await page
			.getByRole("button", { name: NETWORK_LABEL, exact: true })
			.click();
		await expect(page.getByTestId("NetworkList")).toBeVisible();
		const networkOverflow = await page.evaluate(
			() =>
				document.documentElement.scrollWidth -
				document.documentElement.clientWidth,
		);
		expect(
			networkOverflow,
			"no horizontal overflow on the network view",
		).toBeLessThanOrEqual(0);
	});
});
