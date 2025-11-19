// @ts-expect-error no types
import WebTorrent from "webtorrent";

export class Client {
	private readonly peerId: Buffer<ArrayBuffer>;
	private readonly trackers: string[];

	constructor(peerId: Buffer<ArrayBuffer>, trackers: string[]) {
		this.peerId = peerId;
		this.trackers = trackers;
	}

	public async start() {
		const client = this.createClient();

		const magnetURI = "magnet:?xt=urn:btih:72a194af769a0edf16c7edb806bf9ee47cbcb070&dn=ToSeed&tr=wss%3A%2F%2F%3A%3A1%3A45815&tr=udp%3A%2F%2F%3A%3A1%3A45815&tr=http%3A%2F%2F%3A%3A1%3A45815%2Fannounce"

		const torrent = client.add(magnetURI, torrent => {
  			console.log('Client is downloading:', torrent.infoHash)
			for (const file of torrent.files) {
				console.log('Client is downloading file:', file.name);
			}
		});

		torrent.on("ready", () => {
			console.log(
				`Torrent client ready`,
			);
		});

		torrent.on("close", () => {
			console.log(
				`Torrent client closed`,
			);
		});

		return client;
	}

	private createClient() {
		const client = new WebTorrent({
			tracker: {
				announce: this.trackers,
				wrtc: true,
			},
			peerId: this.peerId,
			dht: false,
			utPex: false,
			// secure: true, // TODO what's that
		});

		client.on("error", (err: string | Error) => {
			console.error(`ERROR: ${typeof err === "string" ? err : err.message}`);
		});

		client.on("ready", () => {
			console.log("Client is ready");
		});

		return client;
	}
}
