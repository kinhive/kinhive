import tsrxPlugin from "@tsrx/eslint-plugin";

export default [
	...tsrxPlugin.configs.recommended,
	{
		files: ["packages/web/src/client/**/*.tsrx"],
	},
	{
		ignores: ["**/node_modules/**", "**/dist/**", "target/**"],
	},
];
