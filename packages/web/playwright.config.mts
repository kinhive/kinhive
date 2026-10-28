import { defineConfig, devices } from "@playwright/test";

const baseURL = process.env.UI_BASE_URL ?? "http://localhost:3001";
const username = process.env.UI_BASIC_AUTH_USER;
const password = process.env.UI_BASIC_AUTH_PASS;
const httpCredentials =
	username && password ? { username, password } : undefined;

export default defineConfig({
	testDir: "e2e",
	timeout: 60_000,
	testMatch: ["**/*.spec.mts"],
	fullyParallel: true,
	forbidOnly: !!process.env.CI,
	retries: process.env.CI ? 1 : 0,
	reporter: [
		["list"],
		["html", { open: "never", outputFolder: "playwright-report" }],
	],
	outputDir: "test-results",
	use: {
		baseURL,
		httpCredentials,
		trace: "retain-on-failure",
		screenshot: "only-on-failure",
	},
	projects: [
		{
			name: "desktop",
			use: {
				...devices["Desktop Chrome"],
				viewport: { width: 1280, height: 900 },
			},
		},
		{
			name: "mobile",
			use: {
				...devices["Desktop Chrome"],
				viewport: { width: 390, height: 844 },
				isMobile: false,
				hasTouch: true,
			},
		},
	],
});
