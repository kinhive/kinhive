import js from "@eslint/js";
import tseslint from "typescript-eslint";
import tsrxPlugin from "@tsrx/eslint-plugin";
import eslintConfigPrettier from "eslint-config-prettier";

export default tseslint.config(
	{
		ignores: [
			"**/node_modules/**",
			"**/dist/**",
			"target/**",
			"**/*.d.ts",
			"packages/web/src/client/generated/**",
		],
	},
	{
		files: ["**/*.mts", "**/*.ts", "**/*.mjs", "**/*.js"],
		...js.configs.recommended,
	},
	{
		files: ["**/*.mts", "**/*.ts", "**/*.mjs"],
		extends: [...tseslint.configs.recommended],
		rules: {
			"@typescript-eslint/no-unused-vars": [
				"warn",
				{ argsIgnorePattern: "^_", varsIgnorePattern: "^_" },
			],
			"@typescript-eslint/no-explicit-any": "warn",
		},
	},
	eslintConfigPrettier,
	...tsrxPlugin.configs.recommended,
	{
		files: ["packages/web/src/client/**/*.tsrx"],
	},
);
