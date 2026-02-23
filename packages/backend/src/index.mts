import fs from "node:fs";
import path from "node:path";
import { Iroh, Query } from "@number0/iroh";
import debug from "debug";
import dotenv from "dotenv";
import { keyBytes } from "./shared.mts";
import { createBackendStatsServer } from "./trpc.mts";
import { WatcherManager } from "./WatcherManager.mts";

debug.log = console.info.bind(console);

const decoder = new TextDecoder();

async function readDocStringKey(iroh: Iroh, docId: string, key: string) {
	try {
		const doc = await iroh.docs.open(docId);
		if (!doc) return null;

		const entry = await doc.getOne(
			Query.singleLatestPerKeyExact(keyBytes(key)),
		);
		if (!entry) return null;

		const bytes = await iroh.blobs.readToBytes(entry.hash);
		return decoder.decode(Uint8Array.from(bytes));
	} catch {
		return null;
	}
}

async function loadEnv() {
	const envFile = process.env.NODE_ENV === "test" ? ".env.test" : ".env.local";
	if (!process.env.BACKEND_STATS_PORT) {
		const pkgDir = process.cwd();
		const envPath = path.join(pkgDir, envFile);
		if (fs.existsSync(envPath)) {
			dotenv.config({ path: envPath });
			console.log("Loaded env file:", envPath);
		} else {
			console.warn(`No ${envFile} found; relying on process environment only.`);
		}
	}

	const backendStatsPortRaw = process.env.BACKEND_STATS_PORT || "";
	const backendStatsPort = parseInt(backendStatsPortRaw, 10);
	if (
		!backendStatsPort ||
		Number.isNaN(backendStatsPort) ||
		backendStatsPort <= 0 ||
		backendStatsPort > 65535
	) {
		throw new Error(
			"BACKEND_STATS_PORT must be a valid port between 1 and 65535",
		);
	}

	const irohDataDir = path.resolve(
		process.env.IROH_DATA_DIR || path.join(process.cwd(), ".data", "iroh"),
	);
	await fs.promises.mkdir(irohDataDir, { recursive: true });

	return { backendStatsPort, irohDataDir };
}

async function main() {
	const { backendStatsPort, irohDataDir } = await loadEnv();

	const iroh = await Iroh.persistent(irohDataDir, {
		enableDocs: true,
		// TODO secret key?
		// Avoid public discovery; use only ticket-provided addressing.
		nodeDiscovery: "None" as never,
	});

	const nodeId = await iroh.net.nodeId();
	console.log(`Iroh node started: ${nodeId}`);

	// Initialize WatcherManager and start watchers for existing shares with rootPath
	const watcherManager = new WatcherManager(iroh);
	const docs = await iroh.docs.list();
	for (const d of docs) {
		const rootPath = await readDocStringKey(iroh, d.namespace, "meta:rootPath");
		if (rootPath && d.capability === "Write") {
			try {
				await watcherManager.startWatcher(d.namespace, rootPath);
				console.log(`Started watcher for share ${d.namespace} at ${rootPath}`);
			} catch (err) {
				console.warn(
					`Failed to start watcher for share ${d.namespace} at ${rootPath}:`,
					err,
				);
			}
		}
	}

	const backendServer = createBackendStatsServer(
		iroh,
		irohDataDir,
		watcherManager,
		backendStatsPort,
	);
	console.log(
		`Backend API server listening on http://localhost:${backendStatsPort}`,
	);

	process.on("SIGINT", () => {
		console.log("Shutting down...");
		watcherManager.stopAll();
		backendServer.close(async () => {
			await iroh.node.shutdown();
			process.exit(0);
		});
	});
}

main().catch((err) => {
	console.error(err);
	process.exit(1);
});
