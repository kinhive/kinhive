import EventEmitter from "node:events";
import * as fs from "node:fs";
import * as fsPromises from "node:fs/promises";
import * as path from "node:path";
// @ts-expect-error: No types available
import { Server } from "bittorrent-tracker";
import fastify from "fastify";
import { socksDispatcher } from "fetch-socks";
import WebTorrent from "webtorrent";

const seedDirPath = path.dirname("./ToSeed");
const seedDir = await fsPromises.opendir(seedDirPath);

EventEmitter.setMaxListeners(1000); // TODO each seed use it?
// const readStream = fs.createReadStream(seedDirPath);

const trackerServer = new Server({
	udp: true, // enable udp server? [default=true]
	http: true, // enable http server? [default=true]
	ws: true, // enable websocket server? [default=true]
	stats: true, // enable web-based statistics? [default=true]
	trustProxy: false, // enable trusting x-forwarded-for header for remote IP [default=false]
	filter: (
		infoHash: string,
		_params: unknown,
		cb: (err: Error | null) => void,
	) => {
		// Blacklist/whitelist function for allowing/disallowing torrents. If this option is
		// omitted, all torrents are allowed. It is possible to interface with a database or
		// external system before deciding to allow/deny, because this function is async.

		// It is possible to block by peer id (whitelisting torrent clients) or by secret
		// key (private trackers). Full access to the original HTTP/UDP request parameters
		// are available in `params`.

		// This example only allows one torrent.

		cb(null);

		// If the callback is passed an `Error` object, the torrent will be disallowed
		// and the error's `message` property will be given as the reason.
		// cb(new Error("disallowed torrent"));
	},
});

trackerServer.on("error", (err: Error) => {
	// fatal server error!
	console.log(err.message);
});

trackerServer.on("warning", (err: Error) => {
	// client sent bad data. probably not a problem, just a buggy client.
	console.log(err.message);
});

trackerServer.on("listening", () => {
	// fired when all requested servers are listening

	// HTTP
	const httpAddr = trackerServer.http.address();
	const httpHost = httpAddr.address !== "::" ? httpAddr.address : "localhost";
	const httpPort = httpAddr.port;
	console.log(`HTTP tracker: http://${httpHost}:${httpPort}/announce`);

	// UDP
	const udpAddr = trackerServer.udp.address();
	const udpHost = udpAddr.address;
	const udpPort = udpAddr.port;
	console.log(`UDP tracker: udp://${udpHost}:${udpPort}`);

	// WS
	const wsAddr = trackerServer.ws.address();
	const wsHost = wsAddr.address !== "::" ? wsAddr.address : "localhost";
	const wsPort = wsAddr.port;
	console.log(`WebSocket tracker: ws://${wsHost}:${wsPort}`);
});

// start tracker server listening! Use 0 to listen on a random free port.
const port = 0;
const hostname = "localhost";
trackerServer.listen(port, hostname, () => {
	// Do something on listening...
});

// listen for individual tracker messages from peers:

trackerServer.on("start", (addr: string) => {
	console.log("got start message from " + addr);
});

trackerServer.on("complete", (addr: string) => {});
trackerServer.on("update", (addr: string) => {});
trackerServer.on("stop", (addr: string) => {});

const requiredOpts = {
	infoHash: Buffer.from("012345678901234567890"), // hex string or Buffer
	peerId: Buffer.from("01234567890123456789"), // hex string or Buffer
	announce: ["::1"], // list of tracker server urls
};

const optionalOpts = {
	// Custom webrtc impl, useful in node to specify [wrtc](https://npmjs.com/package/wrtc)
	// wrtc: {},
	getAnnounceOpts: () => {
		// Provide a callback that will be called whenever announce() is called
		// internally (on timer), or by the user
		return {
			uploaded: 0,
			downloaded: 0,
			left: 0,
			customParam: "blah", // custom parameters supported
		};
	},
	// Proxy options (used to proxy requests in node)
	// proxyOpts: {
	// 	// For WSS trackers this is always a http.Agent
	// 	// For UDP trackers this is an object of options for the Socks Connection
	// 	// For HTTP trackers this is either an undici Agent if using Node16 or later, or http.Agent if using versions prior to Node 16, ex:
	// 	socksProxy: socksDispatcher({
	// 		host: "localhost", // TODO "::1"?
	// 		port: 1080,
	// 		type: 5,
	// 	}),
	// 	// Populated with socksProxy if it's provided
	// 	//   httpAgent: new http.Agent(agentOptionsObject),
	// 	//   httpsAgent: new https.Agent(agentOptionsObject)
	// },
};

const client = new WebTorrent({
	tracker: {
		...requiredOpts,
		...optionalOpts,
	},

	dht: false,
});

client.on("error", (err) => {
	console.error(`ERROR: ${typeof err === "string" ? err : err.message}`);
});

console.log(`In dir: '${import.meta.dirname}'`);

for await (const dirent of seedDir) {
	if (dirent.isFile()) {
		const filePath = path.join(seedDirPath, dirent.name);
		client.seed(filePath, {
			announceList: [
				// to test all
				[`wss://${trackerServer.ws.address().address}:${trackerServer.ws.address().port}`],
				[`udp://${trackerServer.udp.address().address}:${trackerServer.udp.address().port}`],
				[`http://${trackerServer.http.address().address}:${trackerServer.http.address().port}/announce`],
			]
		}, (torrent) => {
			console.log(`Seeding file: ${filePath}`);
			console.log(`Magnet URI: ${torrent.magnetURI}`);
		});
	}
}

// const server = fastify();

// server.get("/ping", async (request, reply) => {
// 	return "pong\n";
// });

// server.listen({ port: 8080 }, (err, address) => {
// 	if (err) {
// 		console.error(err);
// 		process.exit(1);
// 	}
// 	console.log(`Server listening at ${address}`);
// });
