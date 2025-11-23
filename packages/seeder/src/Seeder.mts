import EventEmitter from "node:events";
import * as fsPromises from "node:fs/promises";
// @ts-expect-error no types
import WebTorrent from "webtorrent";

EventEmitter.setMaxListeners(1000);

export class Seeder {
	private readonly peerId: Buffer<ArrayBuffer>;
	private readonly announce: string[];
	private readonly seedDirPaths: string[] = [];
	public client: any; // WebTorrent client

	constructor(peerId: Buffer<ArrayBuffer>, announce: string[]) {
		this.peerId = peerId;
		this.announce = announce;
	}

	public addSeedPath(dirPath: string) {
		if (this.seedDirPaths.includes(dirPath)) return;
		this.seedDirPaths.push(dirPath);
	}

	public async start() {
		this.client = this.createClient();
		for (const seedDirPath of this.seedDirPaths) {
			const stat = await fsPromises.stat(seedDirPath);
			if (!stat.isDirectory()) {
				console.warn(`Skipping non-directory path: ${seedDirPath}`);
				continue;
			}
			const torrent = this.client.seed(
				seedDirPath,
				{ private: true },
				// { private: true, announce: this.announce },
				(torrent: any) => {
					console.log(`Seeding directory: ${seedDirPath}`);
					console.log(`Magnet URI: ${torrent.magnetURI}`);
				},
			);
			torrent.on("ready", () => {
				console.log(`Torrent seeder ready for directory: ${seedDirPath}`);
			});
		}
		return this.client;
	}

	private createClient() {
		const client = new WebTorrent({
			tracker: { announce: this.announce, wrtc: true },
			peerId: this.peerId,
			dht: false,
			utPex: false,
		});
		client.on("error", (err: string | Error) => {
			console.error(`ERROR: ${typeof err === "string" ? err : err.message}`);
		});
		client.on("ready", () => console.log("Seeder is ready"));
		return client;
	}
}
