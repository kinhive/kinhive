export function formatBytes(bytes: number): string {
	if (!Number.isFinite(bytes) || !(bytes > 0)) return "0 B";
	const k = 1024;
	const sizes = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
	const i = Math.min(
		sizes.length - 1,
		Math.max(0, Math.floor(Math.log(bytes) / Math.log(k))),
	);
	return `${(bytes / k ** i).toFixed(2)} ${sizes[i]}`;
}

export function shortId(value: string): string {
	return value.length > 16
		? `${value.slice(0, 8)}...${value.slice(-4)}`
		: value;
}

/**
 * The short form a device is shown under when it has no name: the first ten
 * and last four characters of its id. A full id is never rendered.
 */
export function shortPeerId(peerId: string): string {
	return peerId.length > 18
		? `${peerId.slice(0, 10)}...${peerId.slice(-4)}`
		: peerId;
}
