// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import type { MountInfo } from "../../api-contracts.mts";
import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { SettingsTab } from "../SettingsTab.tsrx";

function mountSettingsTab(props: {
	mounts: MountInfo[];
	mountsLoading: boolean;
	mountsError: string | null;
}) {
	const target = document.createElement("div");
	mountComponent(SettingsTab, { target, props });
	return target;
}

// Spec: specs/ui-components.md § "Settings"
describe("SettingsTab", () => {
	it("renders the Locations heading from the dictionary", () => {
		const el = mountSettingsTab({
			mounts: [],
			mountsLoading: false,
			mountsError: null,
		});
		expect(el.textContent).toContain(t("settings.locations"));
	});

	it("shows loading message when loading", () => {
		const el = mountSettingsTab({
			mounts: [],
			mountsLoading: true,
			mountsError: null,
		});
		expect(el.textContent).toContain("Inspecting storage...");
	});

	it("shows error message when errored", () => {
		const el = mountSettingsTab({
			mounts: [],
			mountsLoading: false,
			mountsError: "Failed to load mounts",
		});
		expect(el.textContent).toContain("Failed to load mounts");
	});

	it("shows empty message when no directory mounts", () => {
		const el = mountSettingsTab({
			mounts: [],
			mountsLoading: false,
			mountsError: null,
		});
		expect(el.textContent).toContain("No storage detected.");
	});

	it("lists directory mounts and hides device paths behind details", () => {
		const el = mountSettingsTab({
			mounts: [
				{
					source: "/dev/mapper/vg-root",
					target: "/srv/data",
					fsType: "ext4",
					isReadOnly: false,
					isDirectory: true,
				},
				{
					source: "/dev/sda1",
					target: "/home",
					fsType: "ext4",
					isReadOnly: true,
					isDirectory: true,
				},
			],
			mountsLoading: false,
			mountsError: null,
		});
		expect(el.textContent).toContain("/srv/data");
		expect(el.textContent).toContain("/home");
		expect(el.textContent).toContain("RW");
		expect(el.textContent).toContain("RO");

		const details = el.querySelectorAll("details");
		expect(details.length).toBe(2);
		for (const element of details) {
			expect(element.open).toBe(false);
		}
		expect(details[0]?.textContent).toContain("/dev/mapper/vg-root · ext4");
		expect(details[1]?.textContent).toContain("/dev/sda1 · ext4");
	});

	it("lists only directories, never file bind mounts", () => {
		const el = mountSettingsTab({
			mounts: [
				{
					source: "/dev/mapper/vg-root",
					target: "/srv/data",
					fsType: "ext4",
					isReadOnly: false,
					isDirectory: true,
				},
				{
					source: "/dev/mapper/vg-root",
					target: "/srv/v1.2-archive",
					fsType: "ext4",
					isReadOnly: false,
					isDirectory: true,
				},
				{
					source: "/dev/mapper/vg-root",
					target: "/etc/hostname",
					fsType: "ext4",
					isReadOnly: false,
					isDirectory: false,
				},
				{
					source: "/dev/mapper/vg-root",
					target: "/etc/hosts",
					fsType: "ext4",
					isReadOnly: false,
					isDirectory: false,
				},
				{
					source: "/dev/mapper/vg-root",
					target: "/etc/resolv.conf",
					fsType: "ext4",
					isReadOnly: false,
					isDirectory: false,
				},
			],
			mountsLoading: false,
			mountsError: null,
		});
		expect(el.textContent).toContain("/srv/data");
		expect(el.textContent).toContain("/srv/v1.2-archive");
		expect(el.textContent).not.toContain("/etc/hostname");
		expect(el.textContent).not.toContain("/etc/hosts");
		expect(el.textContent).not.toContain("/etc/resolv.conf");
	});
});
