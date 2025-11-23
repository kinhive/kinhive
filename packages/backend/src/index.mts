import fs from "node:fs";
import type { AddressInfo } from "node:net";
import path from "node:path";
// @ts-expect-error no types
import { Server } from "bittorrent-tracker";
import debug from "debug";
import dotenv from "dotenv";
import { Seeder } from "./Seeder.mts";
import { createBackendStatsServer } from "./trpc.mts";

debug.log = console.info.bind(console);

function loadEnv() {
	// Load only package-local .env.local file
	const pkgDir = process.cwd();
	const envPath = path.join(pkgDir, ".env.local");
	
	if (fs.existsSync(envPath)) {
		dotenv.config({ path: envPath });
		console.log("Loaded env file:", envPath);
	} else {
		console.warn("No .env.local found; relying on process environment only.");
	}

	const trackerPort = parseInt(String(process.env.TRACKER_PORT || ""), 10);
	if (
		!trackerPort ||
		Number.isNaN(trackerPort) ||
		trackerPort <= 0 ||
		trackerPort > 65535
	) {
		throw new Error(
			"TRACKER_PORT must be a valid port number between 1 and 65535 (set TRACKER_PORT)",
		);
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

	let peerIdString = process.env.SEEDER_PEER_ID;
	if (!peerIdString) {
		throw new Error(
			"SEEDER_PEER_ID missing. Define 20-char ASCII in env (e.g. in .env.local).",
		);
	}
	peerIdString = peerIdString.trim();
	if (peerIdString.length !== 20) {
		throw new Error(
			`SEEDER_PEER_ID must be 20 chars; got length ${peerIdString.length}`,
		);
	}
	if (Array.from(peerIdString).some((c) => c.charCodeAt(0) >= 256)) {
		throw new Error("SEEDER_PEER_ID must contain only ASCII characters");
	}

	const filesDirRaw = process.env.SEEDER_FILES_DIR?.trim();
	if (!filesDirRaw) {
		throw new Error(
			"SEEDER_FILES_DIR missing. Provide an absolute or relative path in env.",
		);
	}
	const seedDir = path.resolve(filesDirRaw);

	return {
		trackerPort,
		backendStatsPort,
		peerId: Buffer.from(peerIdString, "ascii"),
		seedDir,
	};
}

function createTrackerServer() {
	const trackerServer = new Server({
		udp: true,
		http: true,
		ws: true,
		stats: false,
		trustProxy: false,
		filter: (
			_infoHash: string,
			_params: unknown,
			cb: (err: Error | null) => void,
		) => {
			cb(null);
		},
	});

	trackerServer.on("error", (err: Error) => console.log(err.message));
	trackerServer.on("warning", (err: Error) => console.log(err.message));
	trackerServer.on("listening", () => console.log("Tracker is listening."));
	trackerServer.on("start", (addr: string) =>
		console.log("got start message from " + addr),
	);

	return trackerServer;
}

async function main() {
	const { trackerPort, backendStatsPort, peerId, seedDir } = loadEnv();
	const hostname = "localhost";
	const trackerServer = createTrackerServer();

	trackerServer.listen(trackerPort, hostname, async () => {
		const websocketAddress = trackerServer.ws?.address() as
			| AddressInfo
			| null
			| undefined;
		const udpAddress = trackerServer.udp6?.address() as
			| AddressInfo
			| null
			| undefined;
		const httpAddress = trackerServer.http?.address() as
			| AddressInfo
			| null
			| undefined;

		const announceList: string[] = [];
		if (websocketAddress) {
			announceList.push(
				`ws://[${websocketAddress.address}]:${websocketAddress.port}`,
			);
		}
		if (udpAddress) {
			announceList.push(`udp://[${udpAddress.address}]:${udpAddress.port}`);
		}
		if (httpAddress) {
			announceList.push(
				`http://[${httpAddress.address}]:${httpAddress.port}/announce`,
			);
		}

		console.log("Announce list:", announceList);

		// Initialize seeder with the announce list from tracker
		const seeder = new Seeder(peerId, announceList);

		// Verify seed directory exists
		if (!fs.existsSync(seedDir)) {
			throw new Error(`Seed directory does not exist: ${seedDir}`);
		}
		if (!fs.statSync(seedDir).isDirectory()) {
			throw new Error(`Seed path is not a directory: ${seedDir}`);
		}

		seeder.addSeedPath(seedDir);
		await seeder.start();

		// Start unified tRPC stats server
		createBackendStatsServer(trackerServer, seeder, backendStatsPort);
		console.log(`Backend stats API listening on port ${backendStatsPort}`);
	});
}

main().catch((err) => {
	console.error(err);
	process.exit(1);
});
