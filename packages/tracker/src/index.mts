import type { AddressInfo } from "node:net";
import path from "node:path";
// @ts-expect-error no types
import { Server } from "bittorrent-tracker";
import debug from "debug";
import dotenv from "dotenv";
import { createTrackerStatsServer } from "./trpc.mts";

debug.log = console.info.bind(console);

function loadEnv() {
	// Load package-local .env.local first, then fall back to package .env, then root .env
	dotenv.config({ path: path.resolve(process.cwd(), ".env.local") });
	dotenv.config({ path: path.resolve(process.cwd(), ".env") });
	const trackerPort =
		process.env.TRACKER_PORT && parseInt(process.env.TRACKER_PORT, 10);
	if (
		!trackerPort ||
		Number.isNaN(trackerPort) ||
		trackerPort <= 0 ||
		trackerPort > 65535
	) {
		throw new Error(
			"TRACKER_PORT must be a valid port number between 1 and 65535",
		);
	}
	const trackerStatsPort =
		process.env.TRACKER_STATS_PORT && parseInt(process.env.TRACKER_STATS_PORT, 10);
	if (
		!trackerStatsPort ||
		Number.isNaN(trackerStatsPort) ||
		trackerStatsPort <= 0 ||
		trackerStatsPort > 65535
	) {
		throw new Error(
			"TRACKER_STATS_PORT must be a valid port number between 1 and 65535",
		);
	}
	return { trackerPort, trackerStatsPort };
}

function createTrackerServer() {
	const trackerServer = new Server({
		udp: true,
		http: true,
		ws: true,
		stats: false,
		trustProxy: false,
		filter: (
			infoHash: string,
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
	const { trackerPort, trackerStatsPort } = loadEnv();
	const hostname = "localhost";
	const trackerServer = createTrackerServer();
	
	trackerServer.listen(trackerPort, hostname, () => {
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
		
		// Start tRPC stats server
		createTrackerStatsServer(trackerServer, trackerStatsPort);
		console.log(`Tracker stats API listening on port ${trackerStatsPort}`);
	});
}

main().catch((err) => {
	console.error(err);
	process.exit(1);
});
