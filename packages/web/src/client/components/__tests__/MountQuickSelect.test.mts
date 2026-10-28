// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import type { MountInfo } from "../../api-contracts.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { MountQuickSelect } from "../MountQuickSelect.tsrx";

function mountQuickSelect(props: {
	mounts: MountInfo[];
	onSelectPath?: (path: string) => void;
}) {
	const target = document.createElement("div");
	mountComponent(MountQuickSelect, {
		target,
		props: { onSelectPath: vi.fn(), ...props },
	});
	return target;
}

const mountEntry = (target: string): MountInfo => ({
	source: "/dev/mapper/vg-root",
	target,
	fsType: "ext4",
	isReadOnly: false,
});

// Spec: specs/ui-components.md § "Mount Quick Select"
describe("MountQuickSelect", () => {
	it("offers only directories as suggestions", () => {
		const el = mountQuickSelect({
			mounts: [
				mountEntry("/"),
				mountEntry("/home"),
				mountEntry("/etc/hostname"),
				mountEntry("/etc/hosts"),
				mountEntry("/etc/resolv.conf"),
			],
		});
		expect(el.textContent).toContain("home");
		expect(el.textContent).not.toContain("hostname");
		expect(el.textContent).not.toContain("hosts");
		expect(el.textContent).not.toContain("resolv.conf");
	});

	it("excludes read-only mounts", () => {
		const el = mountQuickSelect({
			mounts: [{ ...mountEntry("/media/ro"), isReadOnly: true }],
		});
		expect(el.textContent?.trim() ?? "").toBe("");
	});

	it("selects the clicked suggestion path", () => {
		const onSelectPath = vi.fn();
		const el = mountQuickSelect({
			mounts: [mountEntry("/home")],
			onSelectPath,
		});
		const chip = el.querySelector("button") as HTMLButtonElement;
		chip.click();
		expect(onSelectPath).toHaveBeenCalledWith("/home");
	});
});
