import { expect, test } from "@playwright/test";

test("search functionality", async ({ page }) => {
	await page.goto("/");
	await expect(page).toHaveTitle(/Kinhive/);

	// Wait for initial load
	const searchInput = page.locator(
		'input[placeholder="Search torrents or files..."]',
	);
	await expect(searchInput).toBeVisible();

	// Test search with results
	await searchInput.fill("Inception");
	// Wait for the list to update - assuming "Inception" is seeded in the dev environment
	await expect(page.locator("text=Inception (2010)")).toBeVisible();

	// Test search with no results
	await searchInput.fill("NonExistentMovie123");
	// Wait for the empty state to appear
	await expect(page.locator("text=No matching torrents found")).toBeVisible();

	// Clear search
	await searchInput.fill("");
	// Wait for the empty state to disappear (assuming there are torrents)
	await expect(
		page.locator("text=No matching torrents found"),
	).not.toBeVisible();
});
