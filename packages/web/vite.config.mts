import path from "node:path";
import { fileURLToPath } from "node:url";
import { ripple } from "@ripple-ts/vite-plugin";
import tailwindPostcss from "@tailwindcss/postcss";
import autoprefixer from "autoprefixer";
import { defineConfig } from "vite";

const dirname = path.dirname(fileURLToPath(import.meta.url));

export default defineConfig({
	root: path.resolve(dirname, "src/client"),
	publicDir: false,
	plugins: [ripple()],
	css: {
		postcss: {
			plugins: [tailwindPostcss(), autoprefixer()],
		},
	},
	build: {
		outDir: path.resolve(dirname, "public/dist"),
		emptyOutDir: true,
		rollupOptions: {
			input: {
				main: path.resolve(dirname, "src/client/main.mts"),
			},
			output: {
				entryFileNames: "[name].js",
				assetFileNames: "[name].[ext]",
			},
		},
	},
});
