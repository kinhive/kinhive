import { defineConfig, devices } from "@playwright/test";

// TODO make it parallelizable and use more workers locally

export default defineConfig({
	testDir: "tests/e2e",
	testMatch: ["**/*.spec.ts"],
	fullyParallel: false,
	forbidOnly: !!process.env.CI,
	retries: 0,
	workers: 1,
	reporter: [["html", { open: "never" }]],

	use: {
		baseURL: "http://localhost:3001",
		trace: "on-first-retry",
	},

	projects: [
		{
			name: "chromium",
			use: { ...devices["Desktop Chrome"] },
		},
	],
});
