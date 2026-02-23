import type { Iroh } from "@number0/iroh";
import { DocTicket, Query } from "@number0/iroh";
import { initTRPC } from "@trpc/server";
import { createHTTPServer } from "@trpc/server/adapters/standalone";
import { z } from "zod";
import type { WatcherManager } from "./WatcherManager.mts";

const t = initTRPC
	.context<{
		iroh: Iroh;
		irohDataDir: string;
		watcherManager: WatcherManager;
	}>()
	.create();

const encoder = new TextEncoder();
const decoder = new TextDecoder();

const META_READ_TIMEOUT_MS = process.env.NODE_ENV === "test" ? 20 : 100;
const JOIN_TIMEOUT_MS = process.env.NODE_ENV === "test" ? 10_000 : 30_000;

function sleep(ms: number) {
	return new Promise<void>((resolve) => setTimeout(resolve, ms));
}

async function withTimeout<T>(
	promise: Promise<T>,
	ms: number,
): Promise<T | null> {
	return (await Promise.race([
		promise,
		sleep(ms).then(() => null),
	])) as T | null;
}

function keyBytes(key: string): Array<number> {
	return Array.from(encoder.encode(key));
}

async function readDocStringKey(iroh: Iroh, docId: string, key: string) {
	try {
		const doc = await iroh.docs.open(docId);
		if (!doc) return null;

		const entry = await doc.getOne(
			Query.singleLatestPerKeyExact(keyBytes(key)),
		);
		if (!entry) return null;

		// Best-effort: avoid blocking the entire shares list on remote replication.
		const bytes = await withTimeout(
			iroh.blobs.readToBytes(entry.hash),
			META_READ_TIMEOUT_MS,
		);
		if (!bytes) return null;
		return decoder.decode(Uint8Array.from(bytes));
	} catch {
		return null;
	}
}

export const ShareSchema = z.object({
	id: z.string(),
	name: z.string().nullable(),
	createdAt: z.string().nullable(),
	rootPath: z.string().nullable(),
	capability: z.enum(["Read", "Write"]),
});
export type Share = z.infer<typeof ShareSchema>;

export const backendRouter = t.router({
	nodeInfo: t.procedure
		.output(
			z.object({
				nodeId: z.string(),
				nodeAddr: z.object({
					nodeId: z.string(),
					relayUrl: z.string().nullable(),
					addresses: z.array(z.string()).nullable(),
				}),
				activeWatchers: z.number(),
			}),
		)
		.query(async ({ ctx }) => {
			const nodeId = await ctx.iroh.net.nodeId();
			const nodeAddr = await ctx.iroh.net.nodeAddr();
			return {
				nodeId,
				nodeAddr: {
					nodeId: nodeAddr.nodeId,
					relayUrl: nodeAddr.relayUrl ?? null,
					addresses: nodeAddr.addresses ?? null,
				},
				activeWatchers: ctx.watcherManager.activeWatcherCount(),
			};
		}),

	sharesList: t.procedure
		.output(z.array(ShareSchema))
		.query(async ({ ctx }) => {
			const docs = await ctx.iroh.docs.list();
			const shares: Share[] = [];
			for (const d of docs) {
				const name = await readDocStringKey(ctx.iroh, d.namespace, "meta:name");
				const createdAt = await readDocStringKey(
					ctx.iroh,
					d.namespace,
					"meta:createdAt",
				);
				const rootPath = await readDocStringKey(
					ctx.iroh,
					d.namespace,
					"meta:rootPath",
				);
				shares.push({
					id: d.namespace,
					name,
					createdAt,
					rootPath,
					capability: d.capability,
				});
			}
			return shares;
		}),

	shareCreate: t.procedure
		.input(
			z.object({
				name: z.string().trim().min(1).max(200),
				rootPath: z.string().trim().min(1).max(500).optional(),
			}),
		)
		.output(ShareSchema)
		.mutation(async ({ ctx, input }) => {
			const doc = await ctx.iroh.docs.create();
			const author = await ctx.iroh.authors.default();
			const createdAt = new Date().toISOString();
			await doc.setBytes(
				author,
				keyBytes("meta:name"),
				Array.from(encoder.encode(input.name)),
			);
			await doc.setBytes(
				author,
				keyBytes("meta:createdAt"),
				Array.from(encoder.encode(createdAt)),
			);
			if (input.rootPath) {
				await doc.setBytes(
					author,
					keyBytes("meta:rootPath"),
					Array.from(encoder.encode(input.rootPath)),
				);
				// Start watching the filesystem path
				await ctx.watcherManager.startWatcher(doc.id(), input.rootPath);
			}
			return {
				id: doc.id(),
				name: input.name,
				createdAt,
				rootPath: input.rootPath ?? null,
				capability: "Write",
			};
		}),

	shareTicket: t.procedure
		.input(
			z.object({
				docId: z.string(),
				mode: z.enum(["Read", "Write"]),
				addressMode: z
					.enum(["Id", "Relay", "Addresses", "RelayAndAddresses"])
					.optional(),
			}),
		)
		.output(z.object({ ticket: z.string() }))
		.mutation(async ({ ctx, input }) => {
			const doc = await ctx.iroh.docs.open(input.docId);
			if (!doc) throw new Error("Share not found");

			const addressMode = await (async () => {
				if (input.addressMode) return input.addressMode;
				if (process.env.NODE_ENV === "test") return "RelayAndAddresses";
				const nodeAddr = await ctx.iroh.net.nodeAddr();
				return nodeAddr.relayUrl ? "Relay" : "RelayAndAddresses";
			})();

			const ticket = await doc.share(
				input.mode as never,
				// Privacy-first default is relay-only when a relay is available.
				// If no relay is configured, include direct addresses so local multi-peer works out of the box.
				addressMode as never,
			);
			return { ticket: ticket.toString() };
		}),

	shareJoin: t.procedure
		.input(z.object({ ticket: z.string().trim().min(1) }))
		.output(ShareSchema)
		.mutation(async ({ ctx, input }) => {
			const ticket = DocTicket.fromString(input.ticket);
			const doc = await withTimeout(
				ctx.iroh.docs.join(ticket),
				JOIN_TIMEOUT_MS,
			);
			if (!doc) throw new Error("Timed out joining share");

			let rootPath: string | null = null;
			if (ticket.capabilityKind === "Write") {
				rootPath = await readDocStringKey(ctx.iroh, doc.id(), "meta:rootPath");
				if (rootPath) {
					try {
						await ctx.watcherManager.startWatcher(doc.id(), rootPath);
					} catch (err) {
						console.warn(
							`Failed to start watcher for joined share ${doc.id()} at ${rootPath}:`,
							err,
						);
					}
				}
			}

			// Do not synchronously read metadata here: on first join, blobs may not have replicated yet.
			return {
				id: doc.id(),
				name: null,
				createdAt: null,
				rootPath,
				capability: ticket.capabilityKind,
			};
		}),
});

export type BackendRouter = typeof backendRouter;

export function createBackendStatsServer(
	iroh: Iroh,
	irohDataDir: string,
	watcherManager: WatcherManager,
	port: number,
) {
	return createHTTPServer({
		router: backendRouter,
		createContext: () => ({ iroh, irohDataDir, watcherManager }),
	}).listen(port);
}
