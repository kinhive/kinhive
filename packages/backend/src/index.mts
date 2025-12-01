import fs from "node:fs";
import type { AddressInfo } from "node:net";
import path from "node:path";
// @ts-expect-error no types
import { Server } from "bittorrent-tracker";
import debug from "debug";
import dotenv from "dotenv";
import {
	generateKeypair,
	getPublicKey,
	loadTrustedPeers,
	validatePrivateKey,
} from "./PeerAuth.mts";
import { Seeder } from "./Seeder.mts";
import { createBackendStatsServer } from "./trpc.mts";

debug.log = console.info.bind(console);

async function loadEnv() {
	// Load environment file based on NODE_ENV
	const envFile = process.env.NODE_ENV === "test" ? ".env.test" : ".env.local";
	if (!process.env.TRACKER_PORT) {
		// Load only package-local env file
		const pkgDir = process.cwd();
		const envPath = path.join(pkgDir, envFile);

		if (fs.existsSync(envPath)) {
			dotenv.config({ path: envPath });
			console.log("Loaded env file:", envPath);
		} else {
			console.warn(`No ${envFile} found; relying on process environment only.`);
		}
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

	// Require multiple directories via SEEDER_FILES_DIRS (comma-separated). Legacy SEEDER_FILES_DIR is not supported.
	const filesDirsRaw = (process.env.SEEDER_FILES_DIRS || "")
		.split(",")
		.map((s) => s.trim())
		.filter(Boolean);

	if (filesDirsRaw.length === 0) {
		throw new Error(
			"Provide seed directories in env: SEEDER_FILES_DIRS=dir1,dir2",
		);
	}

	const seedDirs = filesDirsRaw.map((p) => path.resolve(p));

	// Load peer authentication configuration
	let peerPrivateKey = process.env.PEER_PRIVATE_KEY;
	if (!peerPrivateKey) {
		console.warn("PEER_PRIVATE_KEY not set. Generating new keypair for you.");
		// Generate a keypair
		const kp = await generateKeypair();
		console.log("Generated new Ed25519 keypair for peer authentication:");
		console.log(`  Private key: ${kp.privateKey}`);
		console.log(`  Public key:  ${kp.publicKey}`);
		console.log("Save the private key to PEER_PRIVATE_KEY in .env.local");
		throw new Error(
			"PEER_PRIVATE_KEY missing. Set it in .env.local (64 hex chars).",
		);
	}

	peerPrivateKey = peerPrivateKey.trim();
	if (!validatePrivateKey(peerPrivateKey)) {
		throw new Error(
			"PEER_PRIVATE_KEY must be a valid Ed25519 private key (64 hex characters).",
		);
	}

	// Log our public key for distribution to other peers
	const pubKey = await getPublicKey(peerPrivateKey);
	console.log(`Our public key (share with trusted peers): ${pubKey}`);

	const trustedPeersJsonPath =
		process.env.TRUSTED_PEERS_JSON || "trusted_peers.json";
	const trustedPeersPath = path.resolve(trustedPeersJsonPath);
	const trustedPeers = loadTrustedPeers(trustedPeersPath);

	return {
		trackerPort,
		backendStatsPort,
		peerId: Buffer.from(peerIdString, "ascii"),
		seedDirs,
		peerPrivateKey,
		trustedPeers,
	};
}

function createTrackerServer() {
	const trackerServer = new Server({
		udp: false, // Disabled for security - UDP cannot support authentication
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
	const {
		trackerPort,
		backendStatsPort,
		peerId,
		seedDirs,
		peerPrivateKey,
		trustedPeers,
	} = await loadEnv();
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
		const seeder = new Seeder(
			peerId,
			announceList,
			peerPrivateKey,
			trustedPeers,
		);

		// Verify and register all seed directories
		for (const seedDir of seedDirs) {
			if (!fs.existsSync(seedDir)) {
				console.warn(`Seed directory does not exist, skipping: ${seedDir}`);
				continue;
			}
			if (!fs.statSync(seedDir).isDirectory()) {
				console.warn(`Seed path is not a directory, skipping: ${seedDir}`);
				continue;
			}

			// Specific Jellyfin-like structure handling
			const moviesPath = path.join(seedDir, "Movies");
			if (fs.existsSync(moviesPath) && fs.statSync(moviesPath).isDirectory()) {
				const movieEntries = await fs.promises.readdir(moviesPath, {
					withFileTypes: true,
				});
				for (const entry of movieEntries) {
					if (entry.isDirectory()) {
						seeder.addSeedPath(path.join(moviesPath, entry.name));
					}
				}
			}

			const tvPath = path.join(seedDir, "TV");
			if (fs.existsSync(tvPath) && fs.statSync(tvPath).isDirectory()) {
				const tvEntries = await fs.promises.readdir(tvPath, {
					withFileTypes: true,
				});
				for (const entry of tvEntries) {
					if (entry.isDirectory()) {
						// Scan for individual seasons within each series
						const seriesPath = path.join(tvPath, entry.name);
						const seasonEntries = await fs.promises.readdir(seriesPath, {
							withFileTypes: true,
						});
						for (const seasonEntry of seasonEntries) {
							if (
								seasonEntry.isDirectory() &&
								seasonEntry.name.match(/^Season \d+$/i)
							) {
								seeder.addSeedPath(path.join(seriesPath, seasonEntry.name));
							}
						}
					}
				}
			}
		}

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
