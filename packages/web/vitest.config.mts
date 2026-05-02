import { ripple } from "@ripple-ts/vite-plugin";
import { defineConfig } from "vitest/config";

export default defineConfig({
	plugins: [ripple()],
	resolve: {
		conditions: ["browser", "import", "default"],
	},
	test: {
		environment: "node",
		globals: true,
		include: ["src/**/*.test.mts"],
		restoreMocks: true,
		clearMocks: true,
	},
});
