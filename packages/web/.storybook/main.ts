import path from "node:path";
import { fileURLToPath } from "node:url";
import tailwindPostcss from "@tailwindcss/postcss";
import autoprefixer from "autoprefixer";
import type { StorybookConfig } from "@storybook/html-vite";
import { mergeConfig, type Plugin, type PluginOption } from "vite";

const dirname = path.dirname(fileURLToPath(import.meta.url));

function skipStorybookTsrxTransform(plugin: PluginOption): PluginOption {
	if (Array.isArray(plugin)) return plugin.map(skipStorybookTsrxTransform);
	if (!plugin || typeof plugin !== "object" || !("name" in plugin))
		return plugin;

	const vitePlugin = plugin as Plugin;
	if (
		!vitePlugin.name.startsWith("storybook") &&
		vitePlugin.name !== "plugin-csf"
	) {
		return plugin;
	}
	if (!vitePlugin.transform) return plugin;

	const transform = vitePlugin.transform;
	return {
		...vitePlugin,
		transform: {
			order: typeof transform === "object" ? transform.order : undefined,
			handler(code, id, options) {
				if (id.includes(".tsrx")) return null;
				if (typeof transform === "function") {
					return transform.call(this, code, id, options);
				}
				return transform.handler.call(this, code, id, options);
			},
		},
	};
}

const config: StorybookConfig = {
	stories: ["../src/client/**/*.stories.@(js|mjs|ts|mts)"],
	addons: ["storybook/viewport"],
	framework: "@storybook/html-vite",
	core: {
		disableTelemetry: true,
	},
	async viteFinal(config) {
		const storybookPlugins = (config.plugins ?? []).map(
			skipStorybookTsrxTransform,
		);
		const guardedConfig = {
			...config,
			plugins: storybookPlugins,
		};

		return mergeConfig(guardedConfig, {
			css: {
				postcss: {
					plugins: [tailwindPostcss(), autoprefixer()],
				},
			},
			resolve: {
				conditions: ["browser", "import", "default"],
			},
			server: {
				fs: {
					allow: [
						path.resolve(dirname, ".."),
						path.resolve(dirname, "../../.."),
					],
				},
			},
		});
	},
};

export default config;
