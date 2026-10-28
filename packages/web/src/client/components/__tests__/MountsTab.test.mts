// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { MountsTab } from "../MountsTab.tsrx";

function mountMountsTab(props: {
	mounts: {
		source: string;
		target: string;
		fsType: string;
		isReadOnly: boolean;
	}[];
	mountsLoading: boolean;
	mountsError: string | null;
}) {
	const target = document.createElement("div");
	mountComponent(MountsTab, { target, props });
	return target;
}

// Spec: specs/ui-components.md § "Mounts Tab"
describe("MountsTab", () => {
	it("renders heading", () => {
		const el = mountMountsTab({
			mounts: [],
			mountsLoading: false,
			mountsError: null,
		});
		expect(el.textContent).toContain(t("nav.settings"));
	});

	it("shows loading message when loading", () => {
		const el = mountMountsTab({
			mounts: [],
			mountsLoading: true,
			mountsError: null,
		});
		expect(el.textContent).toContain("Inspecting storage...");
	});

	it("shows error message when errored", () => {
		const el = mountMountsTab({
			mounts: [],
			mountsLoading: false,
			mountsError: "Failed to load mounts",
		});
		expect(el.textContent).toContain("Failed to load mounts");
	});

	it("shows empty message when no mounts", () => {
		const el = mountMountsTab({
			mounts: [],
			mountsLoading: false,
			mountsError: null,
		});
		expect(el.textContent).toContain("No storage detected.");
	});

	it("renders mount entries", () => {
		const el = mountMountsTab({
			mounts: [
				{
					source: "/dev/sda1",
					target: "/home",
					fsType: "ext4",
					isReadOnly: false,
				},
				{ source: "tmpfs", target: "/tmp", fsType: "tmpfs", isReadOnly: true },
			],
			mountsLoading: false,
			mountsError: null,
		});
		expect(el.textContent).toContain("/home");
		expect(el.textContent).toContain("/dev/sda1 · ext4");
		expect(el.textContent).toContain("RW");
		expect(el.textContent).toContain("/tmp");
		expect(el.textContent).toContain("RO");
	});
});
