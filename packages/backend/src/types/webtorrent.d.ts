// Minimal type declarations for the parts of WebTorrent used in this project.
// Focused on seeding, torrent metadata, and wire extension events.
// Not a complete representation of the WebTorrent API.

import { EventEmitter } from "node:events";

declare module "webtorrent" {
	export interface WebTorrentFile {
		path: string;
		name: string;
		length: number;
	}

	export interface SeedOptions {
		private?: boolean;
		announce?: string[];
	}

	export type WireExtension = (wire: Wire) => void;

	export interface Wire extends EventEmitter {
		peerId?: string;
		type?: string;
		remoteAddress?: string;
		remotePort?: number;
		use(ext: WireExtension): void;
		extended(name: string, buf: Buffer): void;
		destroy(err?: Error): void;
		on(event: string, listener: (...args: unknown[]) => void | Promise<void>): this;
		on(event: string, listener: (buf: Buffer) => void | Promise<void>): this; // overload for extension messages
		once(event: string, listener: (...args: unknown[]) => void | Promise<void>): this;
		once(event: string, listener: (buf: Buffer) => void | Promise<void>): this; // one-time buffer events
	}

	export interface Torrent extends EventEmitter {
		infoHash: string;
		magnetURI: string;
		name: string;
		files: WebTorrentFile[];
		downloaded: number;
		uploaded: number;
		ratio: number;
		numPeers: number;
		on(event: string, listener: (...args: unknown[]) => void | Promise<void>): this;
		on(event: "ready", listener: () => void | Promise<void>): this;
		on(event: "wire", listener: (wire: Wire, addr?: string) => void | Promise<void>): this;
	}

	export interface SeedCallbackTorrent extends Torrent {}

	export interface WebTorrentOptions {
		tracker?: { announce?: string[]; wrtc?: unknown };
		peerId?: Buffer | Uint8Array;
		dht?: boolean;
		utPex?: boolean;
	}

	export interface WebTorrentClient extends EventEmitter {
		torrents: Torrent[];
		seed(
			inputPath: string,
			opts: SeedOptions,
			onseed: (torrent: SeedCallbackTorrent) => void | Promise<void>,
		): Torrent;
		on(event: "error", listener: (err: Error | string) => void | Promise<void>): this;
		on(event: "ready", listener: () => void | Promise<void>): this;
	}

	export default class WebTorrent
		extends EventEmitter
		implements WebTorrentClient
	{
		constructor(opts?: WebTorrentOptions);
		torrents: Torrent[];
		seed(
			inputPath: string,
			opts: SeedOptions,
			onseed: (torrent: SeedCallbackTorrent) => void | Promise<void>,
		): Torrent;
		on(event: "error", listener: (err: Error | string) => void | Promise<void>): this;
		on(event: "ready", listener: () => void | Promise<void>): this;
	}
}
