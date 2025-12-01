import EventEmitter from "node:events";
import * as fsPromises from "node:fs/promises";
import MiniSearch from "minisearch";
import type { TrustedPeersMap } from "./PeerAuth.mts";
import { createPeerAuthExtension } from "./PeerAuthExtension.mts";
import WebTorrent, {
	type WebTorrentClient,
	type WebTorrentFile,
	type Torrent as WebTorrentTorrent,
} from "./types/WebTorrentWrapper.mts";

EventEmitter.setMaxListeners(1000);

export class Seeder {
	private readonly peerId: Buffer<ArrayBuffer>;
	private readonly announce: string[];
	private readonly seedDirPaths: string[] = [];
	public client: WebTorrentClient | undefined; // WebTorrent client
	private searchIndex: MiniSearch;
	private readonly peerPrivateKey: string;
	private readonly trustedPeers: TrustedPeersMap;

	constructor(
		peerId: Buffer<ArrayBuffer>,
		announce: string[],
		peerPrivateKey: string,
		trustedPeers: TrustedPeersMap,
	) {
		this.peerId = peerId;
		this.announce = announce;
		this.peerPrivateKey = peerPrivateKey;
		this.trustedPeers = trustedPeers;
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
						? torrent.files.map((f: WebTorrentFile) => f.path).join(" ")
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

			// Add peer authentication extension to every wire (peer connection)
			torrent.on("wire", (wire) => {
				try {
					const authExtension = createPeerAuthExtension(
						this.peerPrivateKey,
						this.trustedPeers,
					);
					wire.use(authExtension);
				} catch (err) {
					console.error(
						"Failed to attach auth extension:",
						err instanceof Error ? err.message : String(err),
					);
				}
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
