import "../src/tsrx.d.ts";
import type { Preview } from "@storybook/html-vite";
import "../src/client/tailwind.css";

const preview: Preview = {
	parameters: {
		layout: "centered",
	},
};

export default preview;
