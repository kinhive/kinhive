import "dotenv/config"; // side effect of loading env variables from .env file
import EventEmitter from "node:events";
import * as fsPromises from "node:fs/promises";
import * as path from "node:path";
import WebTorrent from "webtorrent";

EventEmitter.setMaxListeners(1000); // TODO each seed use it?

export class Seeder {
	private readonly peerId: string;
	private readonly announce: string[];
	private readonly seedDirPaths: string[] = [];

	constructor(peerId: string, announce: string[]) {
		this.peerId = peerId;
		this.announce = announce;
	}

	public addSeedPath(dirPath: string) {
		if (this.seedDirPaths.includes(dirPath)) {
			return;
		}

		this.seedDirPaths.push(dirPath);
	}

	public async start() {
		const client = this.createClient();

		for (const seedDirPath of this.seedDirPaths) {
			// TODO validate if path is directory
			const stat = await fsPromises.stat(seedDirPath);
			if (!stat.isDirectory()) {
				console.warn(`Skipping non-directory path: ${seedDirPath}`);
				continue;
			}

			// TODO where's a torrent name and web seeds?
			client.seed(
				seedDirPath,
				{
					private: true,
				},
				(torrent) => {
					console.log(`Seeding directory: ${seedDirPath}`);
					console.log(`Magnet URI: ${torrent.magnetURI}`);
				},
			);
		}
	}

	private createClient() {
		const client = new WebTorrent({
			tracker: {
				announce: this.announce,
			},
			peerId: this.peerId,
			dht: false,
		});

		client.on("error", (err) => {
			console.error(`ERROR: ${typeof err === "string" ? err : err.message}`);
		});

		return client;
	}
}
