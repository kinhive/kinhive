export function formatBytes(bytes: number): string {
	if (bytes === 0) return "0 B";
	const k = 1024;
	const sizes = ["B", "KiB", "MiB", "GiB", "TiB"];
	const i = Math.floor(Math.log(bytes) / Math.log(k));
	return `${(bytes / k ** i).toFixed(2)} ${sizes[i]}`;
}

export function shortId(value: string): string {
	return value.length > 16
		? `${value.slice(0, 8)}...${value.slice(-4)}`
		: value;
}
