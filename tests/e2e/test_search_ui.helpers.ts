import fs from "node:fs/promises";
import path from "node:path";
import { expect, type BrowserContext, type Page } from "@playwright/test";
import { E2E_TIMEOUTS } from "./e2eTimeouts.ts";
import { t } from "../../packages/web/src/client/i18n/index.mts";

/** Regex matching the expected page title. Use this in both spec files so a
 *  title change only needs to be updated here. */
export const APP_TITLE_PATTERN = /Kinhive/;

/** Accessible name of the dialog close button, read from the shipped
 *  dictionary so a copy change moves the assertion with it. */
export const DIALOG_CLOSE = t("a11y.close");

/** Admin token shared by the spawned backends and the browser contexts. */
export const E2E_ADMIN_TOKEN =
	process.env.BACKEND_ADMIN_TOKEN || "e2e-admin-token";

function readPort(name: string, fallback: number): number {
	const raw = process.env[name];
	if (raw === undefined || raw === "") return fallback;
	const port = Number(raw);
	if (!Number.isInteger(port) || port < 1 || port > 65535) {
		throw new Error(
			`${name} must be a TCP port between 1 and 65535, got "${raw}"`,
		);
	}
	return port;
}

/** Web port of the first peer server; raise it when 3001 is already taken. */
export const E2E_WEB_PORT = readPort("E2E_WEB_PORT", 3001);

/** Web port of the second peer server; raise it when 3002 is already taken. */
export const E2E_PEER_WEB_PORT = readPort("E2E_PEER_WEB_PORT", 3002);

export function adminAuthHeaders(): Record<string, string> {
	return { Authorization: `Bearer ${E2E_ADMIN_TOKEN}` };
}

/** Seed the stored admin token before any page script runs. */
export async function seedAdminToken(context: BrowserContext) {
	await context.addInitScript((token) => {
		try {
			window.localStorage.setItem("kinhive.adminToken", token);
		} catch {
			// Storage may be unavailable.
		}
	}, E2E_ADMIN_TOKEN);
}

export async function waitForSharesReady(page: Page) {
	await page.waitForFunction(
		() => {
			const pageText = document.body.textContent || "";
			return (
				pageText.includes("Brak udostępnionych folderów") ||
				pageText.includes("Szczegóły")
			);
		},
		{ timeout: E2E_TIMEOUTS.waitForSharesReady },
	);
}

export async function closeShareDetails(page: Page) {
	if (
		!(await page
			.getByText("ID folderu")
			.isVisible()
			.catch(() => false))
	) {
		return;
	}

	await page.getByRole("button", { name: DIALOG_CLOSE }).click();
	await expect(page.getByText("ID folderu")).not.toBeVisible({
		timeout: E2E_TIMEOUTS.detailsFadeOut,
	});
}

export async function openShareDetails(page: Page, shareName?: string) {
	await closeShareDetails(page);

	const card = shareName
		? page.locator("div.group", {
				has: page.getByRole("heading", { name: shareName, exact: true }),
			})
		: page.locator("div.group").first();

	await expect(card).toBeVisible();
	await card.getByRole("button", { name: "Szczegóły" }).click();
	await expect(page.getByRole("button", { name: DIALOG_CLOSE })).toBeVisible();
	await expect(page.getByText("ID folderu")).toBeVisible({
		timeout: E2E_TIMEOUTS.openShareDetails,
	});
}

// ── Filesystem helpers ────────────────────────────────────────────────────────

export async function ensureCleanDir(dirPath: string) {
	await fs.rm(dirPath, { recursive: true, force: true });
	await fs.mkdir(dirPath, { recursive: true });
}

export function makeTestDir(baseDir: string, name: string): string {
	return path.join(baseDir, `${name}-${Date.now()}`);
}

export async function waitForFile(filePath: string, timeoutMs: number) {
	const deadline = Date.now() + timeoutMs;
	while (Date.now() < deadline) {
		try {
			await fs.access(filePath);
			return;
		} catch {
			await new Promise((r) => setTimeout(r, 250));
		}
	}
	throw new Error(
		`Timed out after ${timeoutMs}ms waiting for file: ${filePath}`,
	);
}

/**
 * Wait until the owner has published `relativePath` in the Space's manifest.
 *
 * This is the precondition a ticket actually needs: a ticket issued before the
 * watcher has ingested a file carries a manifest without it, and the reader then
 * waits forever for content nobody published. Polling the manifest waits for the
 * fact instead of guessing how long ingestion takes on this machine.
 */
export async function waitForPublishedPath(
	page: Page,
	shareId: string,
	relativePath: string,
	timeoutMs: number,
	apiBase = "",
) {
	await expect
		.poll(
			async () => {
				const res = await page.request.get(
					`${apiBase}/api/shares/${shareId}/selection`,
					{ headers: adminAuthHeaders() },
				);
				if (!res.ok()) return `HTTP ${res.status()}`;
				const body = (await res.json()) as {
					manifest?: { relativePath?: string }[];
				};
				const paths = (body.manifest ?? []).map((row) => row.relativePath);
				return paths.includes(relativePath) ? "published" : "pending";
			},
			{ timeout: timeoutMs, intervals: [100, 250, 500] },
		)
		.toBe("published");
}

// ── Modal interaction helpers ─────────────────────────────────────────────────

export async function createShareViaModal(
	page: Page,
	name: string,
	rootPath: string,
) {
	await page.getByRole("button", { name: "Udostępnij folder" }).click();
	await expect(
		page.getByRole("heading", { name: "Udostępnij folder" }),
	).toBeVisible();
	await page.getByLabel("Nazwa").fill(name);
	await page.getByLabel("Folder na tym urządzeniu").fill(rootPath);
	await page.getByRole("button", { name: "Udostępnij", exact: true }).click();
	await expect(
		page.getByRole("heading", { name: "Udostępnij folder" }),
	).not.toBeVisible();
	await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
}

export async function joinShareViaModal(
	page: Page,
	ticket: string,
	rootPath?: string,
) {
	await page.getByRole("button", { name: "Dodaj z linku" }).click();
	await expect(
		page.getByRole("heading", { name: "Dodaj folder z linku" }),
	).toBeVisible();
	await page.getByLabel("Link zaproszenia").fill(ticket);
	if (rootPath) {
		await page.getByLabel("Folder na tym urządzeniu").fill(rootPath);
	}
	await page.getByRole("button", { name: "Dodaj", exact: true }).click();
	await expect(
		page.getByRole("heading", { name: "Dodaj folder z linku" }),
	).not.toBeVisible();
}
