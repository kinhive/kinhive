import type { Preview } from "@storybook/html-vite";
import { INITIAL_VIEWPORTS } from "storybook/viewport";
import "../src/client/tailwind.css";

const preview: Preview = {
	globalTypes: {
		theme: {
			description: "Global theme for components",
			toolbar: {
				title: "Theme",
				icon: "circlehollow",
				items: ["light", "dark"],
				dynamicTitle: true,
			},
		},
	},
	initialGlobals: {
		theme: "light",
	},
	parameters: {
		layout: "centered",
		viewport: {
			options: INITIAL_VIEWPORTS,
		},
	},
	decorators: [
		(story, context) => {
			document.documentElement.setAttribute(
				"data-theme",
				String(context.globals.theme ?? "light"),
			);
			return story();
		},
	],
};

export default preview;
