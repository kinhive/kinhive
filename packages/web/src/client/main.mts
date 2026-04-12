import { mount } from "ripple";
import { App } from "./App.ripple";
import { apiQueryClient } from "./cache/queryClient.ts";

declare global {
	interface Window {
		__KINHIVE_TEST_TOOLS__?: {
			setQueryCachePolicy: (
				queryKey: readonly unknown[],
				options: { staleTime?: number; retry?: number },
			) => void;
		};
	}
}

window.__KINHIVE_TEST_TOOLS__ = {
	setQueryCachePolicy: (queryKey, options) => {
		apiQueryClient.setQueryDefaults(queryKey, options);
	},
};

const target = document.getElementById("app");
if (target) {
	mount(App, { target });
} else {
	console.error("App root element not found");
}
