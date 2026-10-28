import type { MountInfo } from "../api-contracts.mts";
import { tf } from "../i18n/index.mts";

/**
 * Find the best-matching mount for a given path.
 * Returns the longest matching mount target.
 */
export function resolveMountForPath(
	path: string,
	mounts: MountInfo[],
): MountInfo | null {
	const normalizedPath = path.length > 1 ? path.replace(/\/$/, "") : path;
	let selected: MountInfo | null = null;

	for (const mount of mounts) {
		const mountPath =
			mount.target.length > 1 ? mount.target.replace(/\/$/, "") : mount.target;
		const isMatch =
			normalizedPath === mountPath ||
			normalizedPath.startsWith(`${mountPath}/`);
		if (!isMatch) continue;

		if (
			!selected ||
			mountPath.length >
				(selected.target.length > 1
					? selected.target.replace(/\/$/, "")
					: selected.target
				).length
		) {
			selected = mount;
		}
	}

	return selected;
}

/**
 * Check if path is on a read-only filesystem.
 */
export function isPathReadOnly(path: string, mounts: MountInfo[]): boolean {
	const mount = resolveMountForPath(path, mounts);
	return mount?.isReadOnly ?? false;
}

/**
 * Get user-friendly error message for read-only location violations.
 */
export function getReadOnlyMountError(
	path: string,
	mounts: MountInfo[],
	purpose: "source" | "target",
): string | null {
	const mount = resolveMountForPath(path, mounts);
	if (!mount?.isReadOnly) return null;

	return purpose === "source"
		? tf("error.readOnlySource", { target: mount.target })
		: tf("error.readOnlyTarget", { target: mount.target });
}

// Known container system-file bind mounts: their targets are regular files,
// not folder locations.
const SYSTEM_FILE_TARGETS: ReadonlySet<string> = new Set([
	"/etc/hostname",
	"/etc/hosts",
	"/etc/resolv.conf",
	"/etc/nsswitch.conf",
	"/etc/localtime",
	"/etc/machine-id",
	"/etc/timezone",
]);

// Timezone databases are trees of files, never folder locations.
const SYSTEM_FILE_PREFIXES: readonly string[] = ["/usr/share/zoneinfo/"];

/**
 * Whether a mount entry names a folder location. The mounts API exposes only
 * source/target/fsType/isReadOnly — it carries no directory flag — so file
 * bind mounts are filtered out client-side by target shape: a known system
 * file, a timezone-database path, or a basename with a file extension is not
 * a folder.
 */
export function isDirectoryMount(mount: MountInfo): boolean {
	const basename = mount.target.split("/").pop() ?? "";
	return (
		!basename.includes(".") &&
		!SYSTEM_FILE_TARGETS.has(mount.target) &&
		!SYSTEM_FILE_PREFIXES.some((prefix) => mount.target.startsWith(prefix))
	);
}
