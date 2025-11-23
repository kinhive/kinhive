import path from "node:path";
import { defineConfig } from "vite";
import { ripple } from 'vite-plugin-ripple';

export default defineConfig({
	root: path.resolve(__dirname, 'src/client'),
	publicDir: false,
	plugins: [ripple()],
	build: {
		outDir: path.resolve(__dirname, 'public/dist'),
		emptyOutDir: true,
		rollupOptions: {
			input: {
				main: path.resolve(__dirname, 'src/client/main.ts'),
			},
			output: {
				entryFileNames: '[name].js',
				assetFileNames: '[name].[ext]',
			},
		},
	},
});
