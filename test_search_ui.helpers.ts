import { expect, type Page } from "@playwright/test";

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
