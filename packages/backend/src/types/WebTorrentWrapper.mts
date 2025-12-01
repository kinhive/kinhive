import type EventEmitter from "node:events";
// Runtime import of the actual JS library
// @ts-expect-error upstream package lacks types
import WebTorrentOriginal from "webtorrent";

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
	peerId: string; // remote peer id after handshake
	type: string; // connection type (tcpIncoming, tcpOutgoing, webrtc, etc.)
	remoteAddress?: string;
	remotePort?: number;
	use(ext: WireExtension): void;
	extended(name: string, buf: Buffer): void;
	destroy(err?: Error): void;
	on(event: string, listener: (...args: unknown[]) => void | Promise<void>): this;
	on(event: string, listener: (buf: Buffer) => void | Promise<void>): this; // buffer payload events (extension protocol)
	once(event: string, listener: (...args: unknown[]) => void | Promise<void>): this;
	once(event: string, listener: (buf: Buffer) => void | Promise<void>): this;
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
		onseed: (torrent: Torrent) => void | Promise<void>,
	): Torrent;
	on(event: "error", listener: (err: Error | string) => void | Promise<void>): this;
	on(event: "ready", listener: () => void | Promise<void>): this;
}

type WebTorrentConstructor = {
	new (opts?: WebTorrentOptions): WebTorrentClient;
} & WebTorrentClient;

// Cast the untyped runtime to our typed interface
const WebTorrentTyped = WebTorrentOriginal as unknown as WebTorrentConstructor;

export default WebTorrentTyped;
