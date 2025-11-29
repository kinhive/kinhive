import EventEmitter from "node:events";
import * as fsPromises from "node:fs/promises";
import MiniSearch from "minisearch";
// @ts-expect-error no types
import WebTorrent from "webtorrent";

EventEmitter.setMaxListeners(1000);

interface WebTorrentFile {
	path: string;
	name: string;
	length: number;
}

interface WebTorrentTorrent {
	infoHash: string;
	magnetURI: string;
	name: string;
	files: WebTorrentFile[];
	downloaded: number;
	uploaded: number;
	ratio: number;
	numPeers: number;
	on(event: string, callback: () => void): void;
}

interface WebTorrentClient {
	seed(
		path: string,
		options: { private: boolean; announce: string[] },
		onseed: (torrent: WebTorrentTorrent) => void,
	): WebTorrentTorrent;
	on(event: string, callback: (err: string | Error) => void): void;
	torrents: WebTorrentTorrent[];
}

export class Seeder {
	private readonly peerId: Buffer<ArrayBuffer>;
	private readonly announce: string[];
	private readonly seedDirPaths: string[] = [];
	public client: WebTorrentClient | undefined; // WebTorrent client
	private searchIndex: MiniSearch;

	constructor(peerId: Buffer<ArrayBuffer>, announce: string[]) {
		this.peerId = peerId;
		this.announce = announce;
		this.searchIndex = new MiniSearch({
			fields: ["name", "files"], // fields to index for full-text search
			storeFields: ["infoHash", "name"], // fields to return with search results
			searchOptions: {
				boost: { name: 2 },
				fuzzy: 0.2,
				prefix: true,
			},
		});
	}

	public addSeedPath(dirPath: string) {
		if (this.seedDirPaths.includes(dirPath)) return;
		this.seedDirPaths.push(dirPath);
	}

	public search(query: string) {
		return this.searchIndex.search(query);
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
				{ private: true, announce: this.announce },
				(torrent: WebTorrentTorrent) => {
					console.log(`Seeding directory: ${seedDirPath}`);
					console.log(`Magnet URI: ${torrent.magnetURI}`);

					const filePaths = torrent.files
						? torrent.files.map((f) => f.path).join(" ")
						: "";
					this.searchIndex.add({
						id: torrent.infoHash,
						infoHash: torrent.infoHash,
						name: torrent.name,
						files: filePaths,
					});
				},
			);
			torrent.on("ready", () => {
				console.log(`Torrent seeder ready for directory: ${seedDirPath}`);
			});
		}
		return this.client;
	}

	private createClient(): WebTorrentClient {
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
