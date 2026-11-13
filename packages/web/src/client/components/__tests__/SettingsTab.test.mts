// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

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
		expect(el.textContent).toContain(t("storage.inspecting"));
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
		expect(el.textContent).toContain(t("storage.empty"));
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

// Spec: specs/ui-components.md § "Settings" [UISHELL-006]
describe("SettingsTab diagnostics export", () => {
	afterEach(() => {
		vi.unstubAllGlobals();
		vi.restoreAllMocks();
	});

	function stubBundleResponse() {
		const blob = new Blob([new Uint8Array([0x50, 0x4b, 0x03, 0x04])], {
			type: "application/zip",
		});
		const fetchMock = vi.fn().mockResolvedValue({
			ok: true,
			status: 200,
			statusText: "OK",
			headers: {
				get: (name: string) => {
					if (name === "x-kinhive-collected-at") {
						return "2026-11-13T12:00:00Z";
					}
					if (name === "content-disposition") {
						return 'attachment; filename="kinhive-diagnostics-0123456-2026-11-13T12:00:00Z.zip"';
					}
					return null;
				},
			},
			blob: async () => blob,
			text: async () => "",
		});
		vi.stubGlobal("fetch", fetchMock);
		return fetchMock;
	}

	function stubDownload() {
		const clicks: string[] = [];
		const createObjectURL = vi.fn(() => "blob:diagnostics");
		const revokeObjectURL = vi.fn();
		vi.stubGlobal("URL", { createObjectURL, revokeObjectURL });
		vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
			this: HTMLAnchorElement,
		) {
			clicks.push(this.download);
		});
		return clicks;
	}

	it("issues one request and saves one file", async () => {
		const fetchMock = stubBundleResponse();
		const clicks = stubDownload();
		const el = mountSettingsTab({
			mounts: [],
			mountsLoading: false,
			mountsError: null,
		});

		const button = el.querySelector("button");
		expect(button?.textContent).toContain(t("settings.exportDiagnostics"));
		button?.click();

		await vi.waitFor(() => expect(clicks.length).toBe(1));
		expect(fetchMock).toHaveBeenCalledTimes(1);
		expect(fetchMock.mock.calls[0]?.[0]).toBe("/api/diagnostics/bundle");
		expect(clicks[0]).toBe(
			"kinhive-diagnostics-0123456-2026-11-13T12:00:00Z.zip",
		);

		await vi.waitFor(() =>
			expect(el.textContent).toContain(t("settings.exportSaved")),
		);
	});

	it("reports a failed export without saving a file", async () => {
		vi.stubGlobal(
			"fetch",
			vi.fn().mockResolvedValue({
				ok: false,
				status: 413,
				statusText: "Payload Too Large",
				headers: { get: () => null },
				text: async () => '{"error":"over the cap"}',
			}),
		);
		const clicks = stubDownload();
		const el = mountSettingsTab({
			mounts: [],
			mountsLoading: false,
			mountsError: null,
		});

		el.querySelector("button")?.click();

		await vi.waitFor(() =>
			expect(el.textContent).toContain(t("settings.exportFailed")),
		);
		expect(clicks).toHaveLength(0);
	});
});
