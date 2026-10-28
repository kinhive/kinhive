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
		},
		{
			source: "/dev/sdb1",
			target: "/mnt/ro",
			fsType: "ext4",
			isReadOnly: true,
		},
		{
			source: "tmpfs",
			target: "/tmp",
			fsType: "tmpfs",
			isReadOnly: false,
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
				},
				{
					source: "/dev/b",
					target: "/data/subdir",
					fsType: "ext4",
					isReadOnly: true,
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
		const fileMount = (target: string): MountInfo => ({
			source: "/dev/mapper/vg-root",
			target,
			fsType: "ext4",
			isReadOnly: false,
		});

		it("keeps directory mount targets", () => {
			expect(isDirectoryMount(fileMount("/"))).toBe(true);
			expect(isDirectoryMount(fileMount("/home"))).toBe(true);
			expect(isDirectoryMount(fileMount("/srv/data"))).toBe(true);
		});

		it("drops container system-file bind mounts", () => {
			expect(isDirectoryMount(fileMount("/etc/hostname"))).toBe(false);
			expect(isDirectoryMount(fileMount("/etc/hosts"))).toBe(false);
			expect(isDirectoryMount(fileMount("/etc/resolv.conf"))).toBe(false);
		});

		it("drops targets whose basename carries a file extension", () => {
			expect(isDirectoryMount(fileMount("/etc/resolv.conf"))).toBe(false);
			expect(isDirectoryMount(fileMount("/srv/backup.tar"))).toBe(false);
		});
	});
});
