// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import type { NodeInfo } from "../../api-contracts.mts";
import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { AppHeader, formatBuildStamp } from "../AppHeader.tsrx";

function mountAppHeader(props: { nodeInfo?: NodeInfo | null }) {
	const target = document.createElement("div");
	mountComponent(AppHeader, {
		target,
		props: {
			isNavOpen: false,
			onToggleNav: vi.fn(),
			onShare: vi.fn(),
			onJoin: vi.fn(),
			menuButtonRef: vi.fn(),
			...props,
		},
	});
	return target;
}

const nodeInfo = (version: string, commit: string): NodeInfo => ({
	nodeId: "a".repeat(64),
	nodeAddr: { nodeId: "a".repeat(64), addresses: [] },
	activeWatchers: 0,
	whitelistedPeers: 0,
	build: { version, commit },
});

// Spec: specs/ui-components.md § "App Shell and Drawer Navigation" [UISHELL-007]
describe("AppHeader build stamp", () => {
	it("shows `version (short-sha)` when nodeInfo is present", () => {
		const el = mountAppHeader({
			nodeInfo: nodeInfo("0.1.0", "0123456789abcdef0123456789abcdef01234567"),
		});

		const stamp = el.querySelector('[data-testid="build-stamp"]');
		expect(stamp).not.toBeNull();
		expect(stamp?.textContent).toBe("0.1.0 (0123456)");
	});

	it("renders no stamp when nodeInfo is null", () => {
		const el = mountAppHeader({ nodeInfo: null });

		expect(el.querySelector('[data-testid="build-stamp"]')).toBeNull();
		expect(el.textContent).toContain(t("app.title"));
	});

	it("renders no stamp when nodeInfo has not arrived yet", () => {
		const el = mountAppHeader({});

		expect(el.querySelector('[data-testid="build-stamp"]')).toBeNull();
	});

	it("shortens only the commit, never the version", () => {
		expect(
			formatBuildStamp(
				nodeInfo("1.2.3", "abcdef0123456789abcdef0123456789abcdef01"),
			),
		).toBe("1.2.3 (abcdef0)");
		expect(formatBuildStamp(nodeInfo("0.1.0", "dev"))).toBe("0.1.0 (dev)");
		expect(formatBuildStamp(null)).toBeNull();
	});
});
