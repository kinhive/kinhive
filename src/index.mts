import type { AddressInfo } from "node:net";
import path from "node:path";
import debug from "debug";
import dotenv from "dotenv";

// debug.enable("*,-simple-peer*,-nat-api*,-nat-pmp");
debug.log = console.info.bind(console);

const { seederIdBuffer, clientIdBuffer, trackerPort } = getEnvVars();

function getEnvVars() {
	dotenv.config({ path: `${path.resolve(process.cwd(), ".env.example")}` });

	const seederPeerIdString = process.env.SEEDER_PEER_ID;
	if (!seederPeerIdString) {
		throw new Error("SEEDER_PEER_ID environment variable is not set");
	}
	if (
		seederPeerIdString.length !== 20 ||
		Array.from(seederPeerIdString).some((char) => char.charCodeAt(0) >= 256)
	) {
		throw new Error(
			"SEEDER_PEER_ID must be a 20-character string of ASCII characters",
		);
	}
	const seederIdBuffer = Buffer.from(seederPeerIdString, "ascii");

	const clientPeerIdString = process.env.CLIENT_PEER_ID;
	if (!clientPeerIdString) {
		throw new Error("CLIENT_PEER_ID environment variable is not set");
	}
	if (
		clientPeerIdString.length !== 20 ||
		Array.from(clientPeerIdString).some((char) => char.charCodeAt(0) >= 256)
	) {
		throw new Error(
			"CLIENT_PEER_ID must be a 20-character string of ASCII characters",
		);
	}
	const clientIdBuffer = Buffer.from(clientPeerIdString, "ascii");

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

	return { seederIdBuffer, clientIdBuffer, trackerPort };
}

async function startTrackerServer(
	then: (announceList: string[]) => Promise<void> | void,
) {
	const hostname = "localhost";
	const trackerServerModule = await import("./tracker-server/index.mts");
	const trackerServer = trackerServerModule.trackerServer;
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

		await then(announceList);
	});

	return trackerServer;
}

async function startSeeder(announceList: string[]) {
	const seederModule = await import("./seeder/index.mts");
	const seeder = new seederModule.Seeder(seederIdBuffer, announceList);
	seeder.addSeedPath("/workspaces/kinhive/src/seeder/ToSeed");
	return await seeder.start();
}

async function startClient(announceList: string[]) {
	const clientModule = await import("./client/index.mts");
	const client = new clientModule.Client(clientIdBuffer, announceList);
	return await client.start();
}

const trackerServer = await startTrackerServer(async (announceList) => {
	const seeder = await startSeeder(announceList);
	const client = await startClient(announceList);
	// await startWebServer(trackerServer, client, seeder);
});

async function startWebServer(trackerServer: any, client: any, seeder: any) {
	const fastifyModule = await import("fastify");
	const server = fastifyModule.default();

	server.get("/ping", async (request, reply) => {
		const x = trackerServer.x;
		const y = client.x;
		const z = seeder.x;
		return "pong\n";
	});

	server.listen({ port: 8080 }, (err, address) => {
		if (err) {
			console.error(err);
			process.exit(1);
		}
		console.log(`Web Server listening at ${address}`);
	});
}
