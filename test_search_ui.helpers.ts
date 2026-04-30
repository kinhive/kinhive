import fs from "node:fs/promises";
import path from "node:path";
import { expect, type Page } from "@playwright/test";

/** Regex matching the expected page title. Use this in both spec files so a
 *  title change only needs to be updated here. */
export const APP_TITLE_PATTERN = /Kinhive/;

export async function waitForSharesReady(page: Page) {
	await page.waitForFunction(
		() => {
			const pageText = document.body.textContent || "";
			return pageText.includes("No shares yet") || pageText.includes("Details");
		},
		{ timeout: 10000 },
	);
}

export async function closeShareDetails(page: Page) {
	if (
		!(await page
			.getByText("Share ID")
			.isVisible()
			.catch(() => false))
	) {
		return;
	}

	await page.locator("button", { hasText: "✕" }).first().click();
	await expect(page.getByText("Share ID")).not.toBeVisible();
}

export async function openShareDetails(page: Page, shareName?: string) {
	await closeShareDetails(page);

	const card = shareName
		? page.locator("div.group", {
				has: page.getByRole("heading", { name: shareName, exact: true }),
			})
		: page.locator("div.group").first();

	await expect(card).toBeVisible();
	await card.getByRole("button", { name: "Details" }).click();
	await expect(page.locator("button", { hasText: "✕" }).first()).toBeVisible();
	await expect(page.getByText("Share ID")).toBeVisible({ timeout: 15000 });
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

// ── Modal interaction helpers ─────────────────────────────────────────────────

export async function createShareViaModal(
	page: Page,
	name: string,
	rootPath: string,
) {
	await page.getByRole("button", { name: "New Share" }).click();
	await expect(
		page.getByRole("heading", { name: "Create Owned Share" }),
	).toBeVisible();
	await page.getByLabel("Share Name").fill(name);
	await page.getByLabel("Local Directory (required)").fill(rootPath);
	await page.getByRole("button", { name: "Create Share" }).click();
	await expect(
		page.getByRole("heading", { name: "Create Owned Share" }),
	).not.toBeVisible();
	await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
}

export async function joinShareViaModal(
	page: Page,
	ticket: string,
	rootPath?: string,
) {
	await page.getByRole("button", { name: "Join Ticket" }).click();
	await expect(
		page.getByRole("heading", { name: "Join Ticket" }),
	).toBeVisible();
	await page.getByLabel("Ticket").fill(ticket);
	if (rootPath) {
		await page.getByLabel("Destination directory").fill(rootPath);
	}
	await page.getByRole("button", { name: "Join Share" }).click();
	await expect(
		page.getByRole("heading", { name: "Join Ticket" }),
	).not.toBeVisible();
}
