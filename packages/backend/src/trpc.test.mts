import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { Iroh, Query } from "@number0/iroh";

import { backendRouter } from "./trpc.mts";
import { WatcherManager } from "./WatcherManager.mts";

const decoder = new TextDecoder();
const encoder = new TextEncoder();

function keyBytes(key: string): Array<number> {
	return Array.from(encoder.encode(key));
}

async function withIrohNode<T>(
	fn: (args: { iroh: any; dir: string }) => Promise<T>,
) {
	const dir = await mkdtemp(join(tmpdir(), "kinhive-iroh-"));
	const iroh = await Iroh.persistent(dir, {
		enableDocs: true,
		nodeDiscovery: "None" as never,
	});

	try {
		return await fn({ iroh, dir });
	} finally {
		await iroh.node.shutdown();
		await rm(dir, { recursive: true, force: true });
	}
}

test("backendRouter: shareCreate persists meta:name and lists shares", async () => {
	await withIrohNode(async ({ iroh, dir }) => {
		const watcherManager = new WatcherManager(iroh);
		const caller = backendRouter.createCaller({
			iroh,
			irohDataDir: dir,
			watcherManager,
		});

		const watchDir = await mkdtemp(join(tmpdir(), "kinhive-test-watch-"));
		try {
			const created = await caller.shareCreate({
				name: "My Share",
				rootPath: watchDir,
			});
			assert.equal(created.name, "My Share");
			assert.equal(created.capability, "Write");
			assert.ok(created.createdAt);
			assert.equal(created.rootPath, watchDir);

			const list = await caller.sharesList();
			const found = list.find((s) => s.id === created.id);
			assert.ok(found);
			assert.equal(found?.name, "My Share");
			assert.ok(found?.createdAt);
			assert.equal(found?.rootPath, watchDir);
		} finally {
			watcherManager.stopAll();
			await rm(watchDir, { recursive: true, force: true });
		}
	});
});

test("backendRouter: shareTicket + shareJoin returns capability from ticket", async () => {
	await withIrohNode(async ({ iroh, dir }) => {
		const watcherManager = new WatcherManager(iroh);
		const caller = backendRouter.createCaller({
			iroh,
			irohDataDir: dir,
			watcherManager,
		});

		const created = await caller.shareCreate({ name: "Ticketed Share" });
		const { ticket } = await caller.shareTicket({
			docId: created.id,
			mode: "Read",
		});

		// Joining on the same node is effectively a no-op for replication,
		// but still validates ticket parsing + join + capability decoding.
		const joined = await caller.shareJoin({ ticket });
		assert.equal(joined.id, created.id);
		assert.equal(joined.capability, "Read");

		const { ticket: writeTicket } = await caller.shareTicket({
			docId: created.id,
			mode: "Write",
		});
		const joinedWrite = await caller.shareJoin({ ticket: writeTicket });
		assert.equal(joinedWrite.id, created.id);
		assert.equal(joinedWrite.capability, "Write");

		const info = await caller.nodeInfo();
		assert.ok(info.nodeId);
		assert.equal(info.nodeAddr.nodeId, info.nodeId);
	});
});

test("backendRouter: shareCreate with rootPath starts filesystem watcher", async () => {
	await withIrohNode(async ({ iroh, dir }) => {
		const watcherManager = new WatcherManager(iroh);
		const caller = backendRouter.createCaller({
			iroh,
			irohDataDir: dir,
			watcherManager,
		});

		// Create a temp directory to watch
		const watchDir = await mkdtemp(join(tmpdir(), "kinhive-watch-"));
		try {
			// Create a share with rootPath
			const created = await caller.shareCreate({
				name: "Watched Share",
				rootPath: watchDir,
			});
			assert.equal(created.name, "Watched Share");
			assert.equal(created.rootPath, watchDir);

			// Verify watcher is active
			assert.equal(watcherManager.activeWatcherCount(), 1);

			// Add a file to the watched directory
			const fs = await import("node:fs/promises");
			await fs.writeFile(join(watchDir, "test.txt"), "Hello from filesystem!");

			// Wait for watcher to pick it up (poll interval + safety margin)
			await new Promise((r) => setTimeout(r, 2500));

			// Verify file is in the doc
			const doc = await iroh.docs.open(created.id);
			assert.ok(doc, "Doc should exist");

			const entry = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("file:test.txt")),
			);
			assert.ok(entry, "File should be in doc");

			const bytes = await iroh.blobs.readToBytes(entry.hash);
			const content = decoder.decode(Uint8Array.from(bytes));
			assert.equal(content, "Hello from filesystem!");

			watcherManager.stopAll();
		} finally {
			await rm(watchDir, { recursive: true, force: true });
		}
	});
});

test("backendRouter: shareJoin starts watcher for write share with rootPath metadata", async () => {
	await withIrohNode(async ({ iroh, dir }) => {
		const watcherManager = new WatcherManager(iroh);
		const caller = backendRouter.createCaller({
			iroh,
			irohDataDir: dir,
			watcherManager,
		});

		const watchDir = await mkdtemp(join(tmpdir(), "kinhive-join-watch-"));
		try {
			const created = await caller.shareCreate({ name: "Join Watcher Seed" });

			const doc = await iroh.docs.open(created.id);
			assert.ok(doc, "Doc should exist");
			const author = await iroh.authors.default();
			await doc.setBytes(
				author,
				keyBytes("meta:rootPath"),
				Array.from(encoder.encode(watchDir)),
			);

			assert.equal(watcherManager.activeWatcherCount(), 0);

			const { ticket } = await caller.shareTicket({
				docId: created.id,
				mode: "Write",
			});

			const joined = await caller.shareJoin({ ticket });
			assert.equal(joined.capability, "Write");
			assert.equal(joined.rootPath, watchDir);
			assert.equal(watcherManager.activeWatcherCount(), 1);

			watcherManager.stopAll();
		} finally {
			await rm(watchDir, { recursive: true, force: true });
		}
	});
});
