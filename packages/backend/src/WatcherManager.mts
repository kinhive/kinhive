import type { Iroh } from "@number0/iroh";
import { ShareWatcher } from "./ShareWatcher.mts";

/**
 * Manages ShareWatcher instances for all shares with rootPath.
 */
export class WatcherManager {
	private iroh: Iroh;
	private watchers: Map<string, ShareWatcher> = new Map();

	constructor(iroh: Iroh) {
		this.iroh = iroh;
	}

	/**
	 * Start a watcher for a share if it has a rootPath.
	 */
	async startWatcher(docId: string, rootPath: string): Promise<void> {
		if (this.watchers.has(docId)) {
			return; // Already watching
		}

		const watcher = new ShareWatcher({
			iroh: this.iroh,
			docId,
			rootPath,
		});

		await watcher.start();
		this.watchers.set(docId, watcher);
	}

	/**
	 * Stop a watcher for a share.
	 */
	stopWatcher(docId: string): void {
		const watcher = this.watchers.get(docId);
		if (watcher) {
			watcher.stop();
			this.watchers.delete(docId);
		}
	}

	/**
	 * Stop all watchers.
	 */
	stopAll(): void {
		for (const watcher of this.watchers.values()) {
			watcher.stop();
		}
		this.watchers.clear();
	}

	/**
	 * Get the number of active watchers.
	 */
	activeWatcherCount(): number {
		return this.watchers.size;
	}
}
