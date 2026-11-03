import { describe, expect, it } from "vitest";
import type { MountInfo } from "../../api-contracts.mts";
import { tf } from "../../i18n/index.mts";
import {
	getReadOnlyMountError,
	isDirectoryMount,
	isPathReadOnly,
	resolveMountForPath,
} from "../mountUtils.mts";

// Spec: specs/web-infrastructure.md § "Mount Utilities"
describe("Mount Utils", () => {
	const mockMounts: MountInfo[] = [
		{
			source: "/dev/sda1",
			target: "/mnt/rw",
			fsType: "ext4",
			isReadOnly: false,
			isDirectory: true,
		},
		{
			source: "/dev/sdb1",
			target: "/mnt/ro",
			fsType: "ext4",
			isReadOnly: true,
			isDirectory: true,
		},
		{
			source: "tmpfs",
			target: "/tmp",
			fsType: "tmpfs",
			isReadOnly: false,
			isDirectory: true,
		},
	];

	describe("resolveMountForPath", () => {
		it("should find exact mount match", () => {
			const mount = resolveMountForPath("/mnt/rw", mockMounts);
			expect(mount?.target).toBe("/mnt/rw");
		});

		it("should find longest matching mount prefix", () => {
			const mount = resolveMountForPath("/mnt/rw/data/file.txt", mockMounts);
			expect(mount?.target).toBe("/mnt/rw");
		});

		it("should return null for unmatched path", () => {
			const mount = resolveMountForPath("/nonexistent", mockMounts);
			expect(mount).toBeNull();
		});

		it("should handle paths without trailing slashes", () => {
			const mount1 = resolveMountForPath("/mnt/rw", mockMounts);
			const mount2 = resolveMountForPath("/mnt/rw/", mockMounts);
			expect(mount1?.target).toBe(mount2?.target);
		});

		it("should prefer longer mount paths", () => {
			const customMounts: MountInfo[] = [
				{
					source: "/dev/a",
					target: "/data",
					fsType: "ext4",
					isReadOnly: false,
					isDirectory: true,
				},
				{
					source: "/dev/b",
					target: "/data/subdir",
					fsType: "ext4",
					isReadOnly: true,
					isDirectory: true,
				},
			];
			const mount = resolveMountForPath("/data/subdir/file.txt", customMounts);
			expect(mount?.target).toBe("/data/subdir");
		});
	});

	describe("isPathReadOnly", () => {
		it("should detect read-only paths", () => {
			expect(isPathReadOnly("/mnt/ro/file.txt", mockMounts)).toBe(true);
		});

		it("should detect writable paths", () => {
			expect(isPathReadOnly("/mnt/rw/file.txt", mockMounts)).toBe(false);
		});

		it("should return false for unmounted paths", () => {
			expect(isPathReadOnly("/unmounted/path", mockMounts)).toBe(false);
		});
	});

	describe("getReadOnlyMountError", () => {
		it("should return error for read-only source", () => {
			const error = getReadOnlyMountError(
				"/mnt/ro/share",
				mockMounts,
				"source",
			);
			expect(error).toBe(tf("error.readOnlySource", { target: "/mnt/ro" }));
			expect(error).toContain("/mnt/ro");
		});

		it("should return error for read-only target", () => {
			const error = getReadOnlyMountError(
				"/mnt/ro/download",
				mockMounts,
				"target",
			);
			expect(error).toBe(tf("error.readOnlyTarget", { target: "/mnt/ro" }));
			expect(error).toContain("/mnt/ro");
		});

		it("should return null for writable paths", () => {
			const error = getReadOnlyMountError(
				"/mnt/rw/share",
				mockMounts,
				"source",
			);
			expect(error).toBeNull();
		});

		it("should return null for unmounted paths", () => {
			const error = getReadOnlyMountError(
				"/unmounted/path",
				mockMounts,
				"source",
			);
			expect(error).toBeNull();
		});
	});

	describe("isDirectoryMount", () => {
		const mountEntry = (target: string, isDirectory: boolean): MountInfo => ({
			source: "/dev/mapper/vg-root",
			target,
			fsType: "ext4",
			isReadOnly: false,
			isDirectory,
		});

		it("keeps directory mount targets", () => {
			expect(isDirectoryMount(mountEntry("/", true))).toBe(true);
			expect(isDirectoryMount(mountEntry("/home", true))).toBe(true);
			expect(isDirectoryMount(mountEntry("/srv/data", true))).toBe(true);
		});

		it("keeps a directory whose name contains a dot", () => {
			expect(isDirectoryMount(mountEntry("/srv/v1.2-archive", true))).toBe(
				true,
			);
		});

		it("drops container system-file bind mounts", () => {
			expect(isDirectoryMount(mountEntry("/etc/hostname", false))).toBe(false);
			expect(isDirectoryMount(mountEntry("/etc/hosts", false))).toBe(false);
			expect(isDirectoryMount(mountEntry("/etc/resolv.conf", false))).toBe(
				false,
			);
		});

		it("trusts the API flag over the target shape", () => {
			expect(isDirectoryMount(mountEntry("/etc/resolv.conf", true))).toBe(true);
			expect(isDirectoryMount(mountEntry("/srv/backup.tar", false))).toBe(
				false,
			);
		});
	});
});
