import EventEmitter from "node:events";
import * as fsPromises from "node:fs/promises";
import * as path from "node:path";
import WebTorrent from "webtorrent";

EventEmitter.setMaxListeners(1000); // TODO each seed use it?

export class Seeder {
	private readonly peerId: string;
	private readonly announce: string[];

	constructor(peerId: string, announce: string[]) {
		this.peerId = peerId;
		this.announce = announce;
	}

	public async start() {
		console.log(`In dir: '${import.meta.dirname}'`);

		const seedDirPath = path.parse(`${import.meta.dirname}/ToSeed/`);

		const seedDir = await fsPromises.opendir(seedDirPath.dir);
		const client = this.createClient();

		for await (const dirent of seedDir) {
			if (dirent.isFile()) {
				const filePath = path.join(seedDirPath.dir, dirent.name);
				client.seed(
					filePath,
					{
						private: true,
					},
					(torrent) => {
						console.log(`Seeding file: ${filePath}`);
						console.log(`Magnet URI: ${torrent.magnetURI}`);
					},
				);
			}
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
