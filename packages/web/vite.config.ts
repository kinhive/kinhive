import path from "node:path";
import tailwindPostcss from "@tailwindcss/postcss";
import autoprefixer from "autoprefixer";
import { defineConfig } from "vite";
import { ripple } from "vite-plugin-ripple";

export default defineConfig({
	root: path.resolve(__dirname, "src/client"),
	publicDir: false,
	plugins: [ripple()],
	css: {
		postcss: {
			plugins: [tailwindPostcss(), autoprefixer()],
		},
	},
	build: {
		outDir: path.resolve(__dirname, "public/dist"),
		emptyOutDir: true,
		rollupOptions: {
			input: {
				main: path.resolve(__dirname, "src/client/main.mts"),
			},
			output: {
				entryFileNames: "[name].js",
				assetFileNames: "[name].[ext]",
			},
		},
	},
});
