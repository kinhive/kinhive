import { expect, test } from "@playwright/test";

test("search functionality", async ({ page }) => {
	await page.goto("/");
	await expect(page).toHaveTitle(/Kinhive/);

	// Wait for initial load
	const searchInput = page.locator(
		'input[placeholder="Search torrents or files..."]',
	);
	await expect(searchInput).toBeVisible();

	// Wait for torrents to load (wait for either a torrent to appear or the "No active torrents found" message)
	// This ensures the initial fetch has completed
	await page.waitForFunction(
		() => {
			const pageText = document.body.textContent || '';
			return pageText.includes('Inception') || pageText.includes('No active torrents found');
		},
		{ timeout: 10000 }
	);

	// Test search with results
	await searchInput.fill("Inception");
	// Wait for the list to update - assuming "Inception" is seeded in the dev environment
	await expect(page.locator("text=Inception (2010)")).toBeVisible();

	// Test search with no results
	await searchInput.click();
	await searchInput.clear();
	await searchInput.pressSequentially("NonExistentMovie123");
	// Wait a moment for the async search to complete
	await page.waitForTimeout(500);
	// Wait for the empty state to appear
	await expect(page.locator("text=No matching torrents found")).toBeVisible();

	// Clear search
	await searchInput.fill("");
	// Wait for the empty state to disappear (assuming there are torrents)
	await expect(
		page.locator("text=No matching torrents found"),
	).not.toBeVisible();
});
