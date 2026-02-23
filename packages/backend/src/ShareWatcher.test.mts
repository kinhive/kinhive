import assert from "node:assert/strict";
import { mkdir, mkdtemp, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { Iroh, Query } from "@number0/iroh";
import { ShareWatcher } from "./ShareWatcher.mts";

const decoder = new TextDecoder();
const encoder = new TextEncoder();

function keyBytes(key: string): Array<number> {
	return Array.from(encoder.encode(key));
}

async function withIrohNode<T>(
	fn: (args: { iroh: Iroh; dir: string }) => Promise<T>,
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

async function sleep(ms: number) {
	await new Promise((r) => setTimeout(r, ms));
}

test("ShareWatcher: syncs files from filesystem to Iroh doc", async () => {
	await withIrohNode(async ({ iroh }) => {
		const watchDir = await mkdtemp(join(tmpdir(), "kinhive-watch-"));
		const doc = await iroh.docs.create();

		try {
			// Create test files
			await writeFile(join(watchDir, "test1.txt"), "Hello World");
			await mkdir(join(watchDir, "subdir"), { recursive: true });
			await writeFile(join(watchDir, "subdir", "test2.txt"), "Nested File");

			// Start watcher with short poll interval
			const watcher = new ShareWatcher({
				iroh,
				docId: doc.id(),
				rootPath: watchDir,
				pollIntervalMs: 100,
			});
			await watcher.start();

			// Wait for initial scan to complete
			await sleep(300);

			// Verify files are in the doc
			const entry1 = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("file:test1.txt")),
			);
			assert.ok(entry1, "test1.txt should be in doc");
			const content1 = await iroh.blobs.readToBytes(entry1.hash);
			assert.equal(decoder.decode(Uint8Array.from(content1)), "Hello World");

			const entry2 = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("file:subdir/test2.txt")),
			);
			assert.ok(entry2, "subdir/test2.txt should be in doc");
			const content2 = await iroh.blobs.readToBytes(entry2.hash);
			assert.equal(decoder.decode(Uint8Array.from(content2)), "Nested File");

			watcher.stop();
		} finally {
			await rm(watchDir, { recursive: true, force: true });
		}
	});
});

test("ShareWatcher: detects file modifications", async () => {
	await withIrohNode(async ({ iroh }) => {
		const watchDir = await mkdtemp(join(tmpdir(), "kinhive-watch-"));
		const doc = await iroh.docs.create();

		try {
			await writeFile(join(watchDir, "modify.txt"), "Initial content");

			const watcher = new ShareWatcher({
				iroh,
				docId: doc.id(),
				rootPath: watchDir,
				pollIntervalMs: 100,
			});
			await watcher.start();
			await sleep(300);

			// Verify initial content
			const entry1 = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("file:modify.txt")),
			);
			assert.ok(entry1);
			const content1 = await iroh.blobs.readToBytes(entry1.hash);
			assert.equal(
				decoder.decode(Uint8Array.from(content1)),
				"Initial content",
			);

			// Modify file
			await sleep(50); // Ensure mtime changes
			await writeFile(join(watchDir, "modify.txt"), "Modified content");
			await sleep(300);

			// Verify modified content
			const entry2 = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("file:modify.txt")),
			);
			assert.ok(entry2);
			const content2 = await iroh.blobs.readToBytes(entry2.hash);
			assert.equal(
				decoder.decode(Uint8Array.from(content2)),
				"Modified content",
			);

			watcher.stop();
		} finally {
			await rm(watchDir, { recursive: true, force: true });
		}
	});
});

test("ShareWatcher: detects file deletions", async () => {
	await withIrohNode(async ({ iroh }) => {
		const watchDir = await mkdtemp(join(tmpdir(), "kinhive-watch-"));
		const doc = await iroh.docs.create();

		try {
			await writeFile(join(watchDir, "delete-me.txt"), "Will be deleted");

			const watcher = new ShareWatcher({
				iroh,
				docId: doc.id(),
				rootPath: watchDir,
				pollIntervalMs: 100,
			});
			await watcher.start();
			await sleep(300);

			// Verify file is in doc
			const entry1 = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("file:delete-me.txt")),
			);
			assert.ok(entry1, "File should exist initially");
			const meta1 = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("meta:file:delete-me.txt")),
			);
			assert.ok(meta1, "File metadata should exist initially");

			// Delete file
			await rm(join(watchDir, "delete-me.txt"));
			await sleep(300);

			// Verify file is removed from doc
			const entry2 = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("file:delete-me.txt")),
			);
			assert.equal(
				entry2,
				null,
				"File should be removed from doc after deletion",
			);
			const meta2 = await doc.getOne(
				Query.singleLatestPerKeyExact(keyBytes("meta:file:delete-me.txt")),
			);
			assert.equal(
				meta2,
				null,
				"File metadata should be removed from doc after deletion",
			);

			watcher.stop();
		} finally {
			await rm(watchDir, { recursive: true, force: true });
		}
	});
});

test("ShareWatcher: handles non-existent directory gracefully", async () => {
	await withIrohNode(async ({ iroh }) => {
		const watchDir = join(tmpdir(), `kinhive-nonexistent-${Date.now()}`);
		const doc = await iroh.docs.create();

		// Should not throw when directory doesn't exist
		const watcher = new ShareWatcher({
			iroh,
			docId: doc.id(),
			rootPath: watchDir,
			pollIntervalMs: 100,
		});

		await watcher.start();
		await sleep(200);

		// Create directory and add file
		await mkdir(watchDir, { recursive: true });
		await writeFile(
			join(watchDir, "late.txt"),
			"Created after watcher started",
		);
		await sleep(300);

		// Verify file is synced
		const entry = await doc.getOne(
			Query.singleLatestPerKeyExact(keyBytes("file:late.txt")),
		);
		assert.ok(entry, "File should be synced after directory creation");

		watcher.stop();
		await rm(watchDir, { recursive: true, force: true });
	});
});
