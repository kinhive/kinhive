import { mount } from "ripple";
import { App } from "./App.tsrx";
import { AdminTokenGate } from "./components/AdminTokenGate.tsrx";
import { BootShell } from "./components/BootShell.tsrx";
import { apiQueryClient } from "./cache/queryClient.mts";
import { resolveStartupAuth } from "./utils/authProbe.mts";
import { installErrorCapture } from "./utils/errorCapture.mts";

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

installErrorCapture();

const target = document.getElementById("app");
if (target) {
	const unmountShell = mount(BootShell, { target });
	resolveStartupAuth().then((screen) => {
		unmountShell();
		mount(screen === "app" ? App : AdminTokenGate, { target });
	});
} else {
	console.error("App root element not found");
}
