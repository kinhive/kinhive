import { mount } from "ripple";
import { App } from "./App.tsrx";
import { AdminTokenGate } from "./components/AdminTokenGate.tsrx";
import { apiQueryClient } from "./cache/queryClient.mts";
import { resolveStartupAuth } from "./utils/authProbe.mts";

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
	resolveStartupAuth().then((screen) => {
		mount(screen === "app" ? App : AdminTokenGate, { target });
	});
} else {
	console.error("App root element not found");
}
