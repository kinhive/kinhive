import type { FileTreeNode, TorrentFile } from "../types.ts";

export function formatBytes(bytes: number): string {
	if (bytes === 0) return "0 B";
	const k = 1024;
	const sizes = ["B", "KB", "MB", "GB", "TB"];
	const i = Math.floor(Math.log(bytes) / Math.log(k));
	return `${(bytes / k ** i).toFixed(2)} ${sizes[i]}`;
}

export function buildFileTree(files: TorrentFile[]): FileTreeNode[] {
	const root: FileTreeNode[] = [];

	for (const file of files) {
		const parts = file.path.split("/");
		let current = root;

		for (let i = 0; i < parts.length; i++) {
			const part = parts[i];
			const isLast = i === parts.length - 1;

			let existing = current.find((node) => node.name === part);

			if (!existing) {
				existing = {
					name: part,
					path: parts.slice(0, i + 1).join("/"),
					isDirectory: !isLast,
					children: isLast ? undefined : [],
					size: isLast ? file.length : undefined,
				};
				current.push(existing);
			}

			if (!isLast && existing.children) {
				current = existing.children;
			}
		}
	}

	return root;
}
