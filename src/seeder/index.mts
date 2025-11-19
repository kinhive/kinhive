import EventEmitter from "node:events";
import * as fsPromises from "node:fs/promises";
import * as path from "node:path";
// @ts-expect-error no types
import WebTorrent from "webtorrent";

EventEmitter.setMaxListeners(1000); // TODO each seed use it?

export class Seeder {
	private readonly peerId: Buffer<ArrayBuffer>;
	private readonly announce: string[];
	private readonly seedDirPaths: string[] = [];

	constructor(peerId: Buffer<ArrayBuffer>, announce: string[]) {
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
			const torrent = client.seed(
				seedDirPath,
				{
					private: true,
					announce: this.announce,
				},
				(torrent) => {
					console.log(`Seeding directory: ${seedDirPath}`);
					console.log(`Magnet URI: ${torrent.magnetURI}`);
				},
			);

			torrent.on("ready", () => {
				console.log(
					`Torrent seeder ready for directory: ${seedDirPath}`,
				);
			});
		}

		return client;
	}

	private createClient() {
		const client = new WebTorrent({
			tracker: {
				announce: this.announce,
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
			console.log("Seeder is ready");
		});

		return client;
	}
}
