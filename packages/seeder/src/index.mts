import fs from "node:fs";
import path from "node:path";
import dotenv from "dotenv";
import { Seeder } from "./Seeder.mts";
import { createSeederStatsServer } from "./trpc.mts";

function loadEnv() {
	// Load package-local .env.local first, then fall back to package .env, then root .env
	dotenv.config({ path: path.resolve(process.cwd(), ".env.local") });
	dotenv.config({ path: path.resolve(process.cwd(), ".env") });
	const peerIdString = process.env.SEEDER_PEER_ID;
	if (!peerIdString || peerIdString.length !== 20) {
		throw new Error("SEEDER_PEER_ID must be a 20 char ASCII string");
	}
	if (Array.from(peerIdString).some((c) => c.charCodeAt(0) >= 256)) {
		throw new Error("SEEDER_PEER_ID must contain only ASCII characters");
	}
	const seederStatsPort =
		process.env.SEEDER_STATS_PORT &&
		parseInt(process.env.SEEDER_STATS_PORT, 10);
	if (
		!seederStatsPort ||
		Number.isNaN(seederStatsPort) ||
		seederStatsPort <= 0 ||
		seederStatsPort > 65535
	) {
		throw new Error(
			"SEEDER_STATS_PORT must be a valid port number between 1 and 65535",
		);
	}
	const filesDirRaw = process.env.SEEDER_FILES_DIR?.trim();
	const seedDir =
		filesDirRaw && filesDirRaw.length > 0
			? path.resolve(filesDirRaw)
			: path.resolve(process.cwd(), "ToSeed");
	return {
		peerId: Buffer.from(peerIdString, "ascii"),
		seederStatsPort,
		seedDir,
	};
}

async function main() {
	const { peerId, seederStatsPort, seedDir } = loadEnv();
	// Announce list expected to be provided externally; placeholder for now
	const announce = (process.env.TRACKER_ANNOUNCE?.split(",") ?? []).filter(
		Boolean,
	);
	if (announce.length === 0) {
		console.warn(
			"No announce URLs provided via TRACKER_ANNOUNCE env variable.",
		);
	}
	const seeder = new Seeder(peerId, announce);
	// Ensure seed directory exists (auto-create)
	try {
		if (!fs.existsSync(seedDir)) {
			fs.mkdirSync(seedDir, { recursive: true });
			console.log(`Created seed directory: ${seedDir}`);
		}
	} catch (e) {
		console.error(`Failed to ensure seed directory exists: ${seedDir}`, e);
	}
	seeder.addSeedPath(seedDir);
	await seeder.start();

	// Start tRPC stats server
	createSeederStatsServer(seeder, seederStatsPort);
	console.log(`Seeder stats API listening on port ${seederStatsPort}`);
}

main().catch((err) => {
	console.error(err);
	process.exit(1);
});
