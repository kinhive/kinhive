import type { AddressInfo } from "node:net";
import dotenv from 'dotenv'

dotenv.config();

const peerIdString = process.env.PEER_ID;
if (!peerIdString) {
	throw new Error("PEER_ID environment variable is not set");
}
if (peerIdString.length !== 20) {
	throw new Error("PEER_ID must be a 20-character UTF-16 string");
}

const trackerPort = process.env.TRACKER_PORT && parseInt(process.env.TRACKER_PORT, 10);
if (!trackerPort || (Number.isNaN(trackerPort) || trackerPort <= 0 || trackerPort > 65535)) {
	throw new Error("TRACKER_PORT must be a valid port number between 1 and 65535");
}

// start tracker server listening! Use 0 to listen on a random free port.
const hostname = "localhost";
const trackerServer = (await import("./tracker-server/index.mts"))
	.trackerServer;
trackerServer.listen(trackerPort, hostname, async () => {
	// Do something on listening...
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
			`wss://${websocketAddress.address}:${websocketAddress.port}`,
		);
	}
	if (udpAddress) {
		announceList.push(`udp://${udpAddress.address}:${udpAddress.port}`);
	}
	if (httpAddress) {
		announceList.push(
			`http://${httpAddress.address}:${httpAddress.port}/announce`,
		);
	}

	const seeder = new (await import("./seeder/index.mts")).Seeder(
		peerIdString,
		announceList.flat(),
	);
	seeder.start();
});

const server = (await import("fastify")).default();

server.get("/ping", async (request, reply) => {
	return "pong\n";
});

server.listen({ port: 8080 }, (err, address) => {
	if (err) {
		console.error(err);
		process.exit(1);
	}
	console.log(`Web Server listening at ${address}`);
});
