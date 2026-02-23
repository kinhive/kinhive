import fs from "node:fs";
import path from "node:path";
import type { AuthorId, Doc, Iroh } from "@number0/iroh";
import { encoder, keyBytes } from "./shared.mts";

export type WatcherConfig = {
	iroh: Iroh;
	docId: string;
	rootPath: string;
	pollIntervalMs?: number;
};

export class ShareWatcher {
	private iroh: Iroh;
	private docId: string;
	private rootPath: string;
	private pollIntervalMs: number;
	private intervalHandle: NodeJS.Timeout | null = null;
	private fileStates: Map<string, { size: number; mtimeMs: number }> =
		new Map();

	constructor(config: WatcherConfig) {
		this.iroh = config.iroh;
		this.docId = config.docId;
		this.rootPath = path.resolve(config.rootPath);
		this.pollIntervalMs = config.pollIntervalMs ?? 2000;
	}

	/**
	 * Start watching the directory.
	 */
	async start(): Promise<void> {
		// Ensure directory exists
		await fs.promises.mkdir(this.rootPath, { recursive: true });

		// Initial scan
		await this.scan();

		// Start polling
		this.intervalHandle = setInterval(() => {
			this.scan().catch((err) => {
				console.error(`[ShareWatcher] Scan error for ${this.docId}:`, err);
			});
		}, this.pollIntervalMs);
	}

	/**
	 * Stop watching.
	 */
	stop(): void {
		if (this.intervalHandle) {
			clearInterval(this.intervalHandle);
			this.intervalHandle = null;
		}
	}

	/**
	 * Scan the directory and sync changes to Iroh doc.
	 */
	private async scan(): Promise<void> {
		const doc = await this.iroh.docs.open(this.docId);
		if (!doc) {
			throw new Error(`Doc ${this.docId} not found`);
		}

		const author = await this.iroh.authors.default();
		const currentFiles = new Set<string>();

		// Recursively walk directory
		const walk = async (dir: string) => {
			// TODO use iterators to avoid loading all entries at once
			const entries = await fs.promises.readdir(dir, { withFileTypes: true });
			for (const entry of entries) {
				const fullPath = path.join(dir, entry.name);
				if (entry.isDirectory()) {
					// TODO make it non-recursive
					await walk(fullPath);
				} else if (entry.isFile()) {
					const relPath = path
						.relative(this.rootPath, fullPath)
						.split(path.sep)
						.join("/");
					currentFiles.add(relPath);

					const stats = await fs.promises.stat(fullPath);
					const oldState = this.fileStates.get(relPath);

					// Check if file changed (new or modified)
					if (
						!oldState ||
						oldState.size !== stats.size ||
						oldState.mtimeMs !== stats.mtimeMs
					) {
						await this.syncFileToDoc(doc, author, relPath, fullPath, stats);
						this.fileStates.set(relPath, {
							size: stats.size,
							mtimeMs: stats.mtimeMs,
						});
					}
				} else if (entry.isSymbolicLink()) {
				}
			}
		};

		try {
			await walk(this.rootPath);
		} catch (err) {
			// If directory doesn't exist or is inaccessible, just skip
			if ((err as NodeJS.ErrnoException).code !== "ENOENT") {
				throw err;
			}
		}

		// Delete files from doc that no longer exist locally
		for (const [relPath, _state] of this.fileStates.entries()) {
			if (!currentFiles.has(relPath)) {
				const fileKey = `file:${relPath}`;
				const metaKey = `meta:file:${relPath}`;
				await doc.delete(author, keyBytes(fileKey));
				await doc.delete(author, keyBytes(metaKey));
				this.fileStates.delete(relPath);
			}
		}
	}

	/**
	 * Sync a single file to the Iroh doc.
	 */
	private async syncFileToDoc(
		doc: Doc,
		author: AuthorId,
		relPath: string,
		fullPath: string,
		stats: fs.Stats,
	): Promise<void> {
		const content = await fs.promises.readFile(fullPath);
		const contentArray = Array.from(content);

		// Store file content as a blob
		const fileKey = `file:${relPath}`;
		await doc.setBytes(author, keyBytes(fileKey), contentArray);

		// Store file metadata
		const metaKey = `meta:file:${relPath}`;
		const metadata = JSON.stringify({
			size: stats.size,
			mtimeMs: stats.mtimeMs,
		});
		await doc.setBytes(
			author,
			keyBytes(metaKey),
			Array.from(encoder.encode(metadata)),
		);
	}
}
