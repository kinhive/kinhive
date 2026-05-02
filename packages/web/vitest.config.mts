import { defineConfig } from "vitest/config";

export default defineConfig({
	test: {
		environment: "node",
		globals: true,
		include: ["src/**/*.test.mts"],
		restoreMocks: true,
		clearMocks: true,
	},
});
