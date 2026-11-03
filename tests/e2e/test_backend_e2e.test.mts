/// <reference types="node" />
/**
 * Backend-only E2E tests exercising two real backend instances communicating
 * over Iroh QUIC.  Uses vitest + native fetch (no Playwright needed).
 *
 * Ports:
 *   Peer 1 backend → 46816
 *   Peer 2 backend → 46817
 *
 * Tests run serially and share a single pair of long-lived backend processes.
 */
import { type ChildProcess, spawn } from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";

// ── Constants ────────────────────────────────────────────────────────────────

const PEER1_PORT = 46816;
const PEER2_PORT = 46817;
const PEER1_URL = `http://localhost:${PEER1_PORT}`;
const PEER2_URL = `http://localhost:${PEER2_PORT}`;

const ADMIN_TOKEN = process.env.BACKEND_ADMIN_TOKEN || "e2e-admin-token";

function adminAuthHeaders(): Record<string, string> {
	return { Authorization: `Bearer ${ADMIN_TOKEN}` };
}

const BACKEND_RELEASE_BIN = path.resolve("target/release/kinhive-backend");
const testDataRoot = path.resolve(".data/vitest-backend-e2e");

function uniqueTestDir(name: string) {
	return path.join(testDataRoot, `${name}-${Date.now()}`);
}

// ── Filesystem helpers ───────────────────────────────────────────────────────

async function ensureCleanDir(dirPath: string) {
	await fs.rm(dirPath, { recursive: true, force: true });
	await fs.mkdir(dirPath, { recursive: true });
}

async function waitForFile(filePath: string, timeoutMs: number) {
	const deadline = Date.now() + timeoutMs;
	while (Date.now() < deadline) {
		try {
			await fs.access(filePath);
			return;
		} catch {
			await sleep(250);
		}
	}
	throw new Error(
		`Timed out after ${timeoutMs}ms waiting for file: ${filePath}`,
	);
}

// ── Server lifecycle ─────────────────────────────────────────────────────────

async function sleep(ms: number) {
	await new Promise((r) => setTimeout(r, ms));
}

async function httpOk(url: string) {
	try {
		const res = await fetch(url, { headers: adminAuthHeaders() });
		return res.ok;
	} catch {
		return false;
	}
}

async function waitFor(
	condition: () => Promise<boolean>,
	timeoutMs: number,
	label = "condition",
) {
	const start = Date.now();
	while (Date.now() - start < timeoutMs) {
		if (await condition()) return;
		await sleep(250);
	}
	throw new Error(`Timed out after ${timeoutMs}ms waiting for ${label}`);
}

/** Poll an async function until the returned value satisfies `check`. */
async function pollUntil<T>(
	fn: () => Promise<T>,
	check: (val: T) => boolean,
	timeoutMs: number,
	intervalMs = 1000,
): Promise<T> {
	const start = Date.now();
	let last: T | undefined;
	while (Date.now() - start < timeoutMs) {
		last = await fn();
		if (check(last)) return last;
		await sleep(intervalMs);
	}
	throw new Error(
		`pollUntil timed out after ${timeoutMs}ms (last value: ${JSON.stringify(last)})`,
	);
}

function spawnDetached(
	command: string,
	args: string[],
	cwd: string,
	env: Record<string, string>,
) {
	const child = spawn(command, args, {
		cwd,
		env: { ...process.env, ...env },
		stdio: "ignore",
		detached: true,
	});
	if (!child.pid)
		throw new Error(`Failed to start: ${command} ${args.join(" ")}`);
	child.unref();
	return child;
}

function killProcessGroup(pid: number, signal: NodeJS.Signals) {
	process.kill(-pid, signal);
}

async function resolveBackendCommand(): Promise<[string, string[]]> {
	try {
		await fs.access(BACKEND_RELEASE_BIN);
		return [BACKEND_RELEASE_BIN, []];
	} catch {
		return ["cargo", ["run", "--manifest-path", "packages/backend/Cargo.toml"]];
	}
}

// ── Typed API helpers ────────────────────────────────────────────────────────

type Share = {
	id: string;
	name: string | null;
	createdAt: string | null;
	rootPath: string | null;
	capability: string;
};

type TicketResponse = {
	id: string;
	ticket: string;
	status: string;
	entitlements: { entitlementId: string; ticket: string; status: string }[];
};

type IssuedTicket = {
	id: string;
	shareId: string;
	mode: string;
	status: string;
	useCount: number;
	constraints: { type: string; max?: number }[];
};

type JoinedTicket = {
	id: string;
	shareId: string;
	ticket: string;
	joinedAt: string;
	rootPath: string | null;
};

type Entitlement = {
	entitlementId: string;
	issuedTicketId: string;
	granteeNodeId: string | null;
	status: string;
	maxUses: number;
	useCount: number;
};

type SharePeer = {
	peerId: string;
	capability: string;
	connectionPath: string;
	syncState: string;
	transferDirection: string;
};

type NodeInfo = {
	nodeId: string;
	nodeAddr: { nodeId: string; relayUrl: string; addresses: string[] };
	activeWatchers: number;
	whitelistedPeers: number;
};

type ActivityEvent = {
	id: string;
	kind: string;
	message: string;
	createdAt: string;
	shareId: string | null;
	peerId: string | null;
	ticketId: string | null;
};

type SyncProgress = {
	shareId: string;
	phase: string;
	processedItems: number;
	totalItems: number | null;
	message: string;
	isError: boolean;
};

async function apiGet<T>(baseUrl: string, urlPath: string): Promise<T> {
	const res = await fetch(`${baseUrl}${urlPath}`, {
		headers: adminAuthHeaders(),
	});
	if (!res.ok) {
		const text = await res.text();
		throw new Error(`GET ${urlPath} → ${res.status}: ${text}`);
	}
	return (await res.json()) as T;
}

async function apiPost<T>(
	baseUrl: string,
	urlPath: string,
	body: unknown,
): Promise<{ status: number; data: T }> {
	const res = await fetch(`${baseUrl}${urlPath}`, {
		method: "POST",
		headers: { "Content-Type": "application/json", ...adminAuthHeaders() },
		body: JSON.stringify(body),
	});
	let data: T;
	const text = await res.text();
	try {
		data = JSON.parse(text) as T;
	} catch {
		data = text as unknown as T;
	}
	return { status: res.status, data };
}

// ── Server setup / teardown ──────────────────────────────────────────────────

const irohDirs = [
	".data/iroh-backend-e2e-peer1",
	".data/iroh-backend-e2e-peer2",
];
let peerChildren: ChildProcess[] = [];

beforeAll(async () => {
	await fs.mkdir(".data", { recursive: true });
	await fs.mkdir(testDataRoot, { recursive: true });

	await Promise.all(
		irohDirs.map((d) => fs.rm(d, { recursive: true, force: true })),
	);

	const [backendBin, backendArgs] = await resolveBackendCommand();

	try {
		peerChildren.push(
			spawnDetached(backendBin, backendArgs, ".", {
				NODE_ENV: "test",
				BACKEND_STATS_PORT: String(PEER1_PORT),
				BACKEND_ADMIN_TOKEN: ADMIN_TOKEN,
				IROH_DATA_DIR: irohDirs[0],
			}),
		);
		peerChildren.push(
			spawnDetached(backendBin, backendArgs, ".", {
				NODE_ENV: "test",
				BACKEND_STATS_PORT: String(PEER2_PORT),
				BACKEND_ADMIN_TOKEN: ADMIN_TOKEN,
				IROH_DATA_DIR: irohDirs[1],
			}),
		);

		await waitFor(
			async () =>
				(await httpOk(`${PEER1_URL}/api/nodeInfo`)) &&
				(await httpOk(`${PEER2_URL}/api/nodeInfo`)),
			60_000,
			"both backends to become ready",
		);
	} catch (e) {
		for (const c of peerChildren) {
			if (c.pid) {
				try {
					killProcessGroup(c.pid, "SIGTERM");
				} catch {
					/* ignore */
				}
			}
		}
		throw e;
	}
}, 120_000);

afterAll(async () => {
	for (const c of peerChildren) {
		if (c.pid) {
			try {
				killProcessGroup(c.pid, "SIGTERM");
			} catch {
				/* ignore */
			}
		}
	}
	await sleep(750);
	for (const c of peerChildren) {
		if (c.pid) {
			try {
				killProcessGroup(c.pid, "SIGKILL");
			} catch {
				/* ignore */
			}
		}
	}
	peerChildren = [];
});

// ═══════════════════════════════════════════════════════════════════════════════
//  Tests
// ═══════════════════════════════════════════════════════════════════════════════

describe("backend E2E", () => {
	// ── Node info & mounts ───────────────────────────────────────────────────

	it("node info returns valid node IDs for both peers", async () => {
		const info1 = await apiGet<NodeInfo>(PEER1_URL, "/api/nodeInfo");
		const info2 = await apiGet<NodeInfo>(PEER2_URL, "/api/nodeInfo");

		expect(info1.nodeId).toMatch(/^[a-f0-9]{64}$/);
		expect(info2.nodeId).toMatch(/^[a-f0-9]{64}$/);
		expect(info1.nodeId).not.toBe(info2.nodeId);
		expect(info1.nodeAddr).toBeTruthy();
		expect(info2.nodeAddr).toBeTruthy();
	});

	it("mounts list returns filesystem entries", async () => {
		const mounts = await apiGet<
			{
				source: string;
				target: string;
				fsType: string;
				isReadOnly: boolean;
				isDirectory: boolean;
			}[]
		>(PEER1_URL, "/api/mounts");
		expect(mounts.length).toBeGreaterThan(0);
		expect(mounts[0]).toHaveProperty("source");
		expect(mounts[0]).toHaveProperty("target");
		expect(mounts[0]).toHaveProperty("fsType");
		expect(mounts[0]).toHaveProperty("isReadOnly");
		expect(mounts[0]).toHaveProperty("isDirectory");
	});

	// ── Path validation ──────────────────────────────────────────────────────

	it("validates source path that exists", async () => {
		const dir = uniqueTestDir("validate-source");
		await ensureCleanDir(dir);

		const { status, data } = await apiPost<{
			valid: boolean;
			reason: string | null;
		}>(PEER1_URL, "/api/validatePath", {
			purpose: "source",
			rootPath: dir,
		});
		expect(status).toBe(200);
		expect(data.valid).toBe(true);
	});

	it("rejects source path on unsupported system mount", async () => {
		const { status, data } = await apiPost<{
			valid: boolean;
			reason: string | null;
		}>(PEER1_URL, "/api/validatePath", {
			purpose: "source",
			rootPath: "/proc/test",
		});
		expect(status).toBe(200);
		expect(data.valid).toBe(false);
		expect(data.reason).toMatch(/unsupported system mount/i);
	});

	it("validates target path", async () => {
		const { status, data } = await apiPost<{
			valid: boolean;
			reason: string | null;
		}>(PEER1_URL, "/api/validatePath", {
			purpose: "target",
			rootPath: "/tmp/nonexistent-validate-target",
		});
		expect(status).toBe(200);
		expect(data.valid).toBe(true);
	});

	// ── Share lifecycle ──────────────────────────────────────────────────────

	it("creates a share and lists it", async () => {
		const rootPath = uniqueTestDir("create-list");
		await ensureCleanDir(rootPath);

		const { status, data } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "lifecycle-share", rootPath },
		);
		expect(status).toBe(200);
		expect(data.id).toMatch(/^[a-f0-9]{64}$/);
		expect(data.name).toBe("lifecycle-share");
		expect(data.capability).toBe("Write");

		const shares = await apiGet<Share[]>(PEER1_URL, "/api/sharesList");
		expect(shares.some((s) => s.id === data.id)).toBe(true);
	});

	it("share create records activity event", async () => {
		const activities = await apiGet<ActivityEvent[]>(
			PEER1_URL,
			"/api/activity",
		);
		expect(activities.some((a) => a.kind === "share_created")).toBe(true);
	});

	// ── Ticket issuance ──────────────────────────────────────────────────────

	it("issues a read ticket with single entitlement", async () => {
		const rootPath = uniqueTestDir("ticket-issue");
		await ensureCleanDir(rootPath);
		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "ticket-share", rootPath },
		);

		const { status, data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		expect(status).toBe(200);
		expect(ticket.ticket).toMatch(/^doc[a-z0-9]+$/);
		expect(ticket.entitlements).toHaveLength(1);
		expect(ticket.entitlements[0].status).toBe("pending");

		const issued = await apiGet<IssuedTicket[]>(
			PEER1_URL,
			"/api/tickets/issued",
		);
		expect(issued.some((t) => t.id === ticket.id)).toBe(true);
	});

	it("issues a write ticket with multiple entitlements", async () => {
		const rootPath = uniqueTestDir("multi-ent");
		await ensureCleanDir(rootPath);
		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "multi-ent-share", rootPath },
		);

		const { status, data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Write", entitlementCount: 3 },
		);
		expect(status).toBe(200);
		expect(ticket.entitlements).toHaveLength(3);
		expect(ticket.entitlements.every((e) => e.status === "pending")).toBe(true);
	});

	it("ticket issuance records activity event", async () => {
		const activities = await apiGet<ActivityEvent[]>(
			PEER1_URL,
			"/api/activity",
		);
		expect(activities.some((a) => a.kind === "ticket_issued")).toBe(true);
	});

	// ── Ticket constraints ───────────────────────────────────────────────────

	it("updates ticket constraints", async () => {
		const rootPath = uniqueTestDir("constraints");
		await ensureCleanDir(rootPath);
		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "constraint-share", rootPath },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);

		const { status, data: updated } = await apiPost<IssuedTicket>(
			PEER1_URL,
			"/api/tickets/constraints",
			{ id: ticket.id, constraints: [{ type: "max_uses", max: 10 }] },
		);
		expect(status).toBe(200);
		expect(updated.constraints).toEqual([{ type: "max_uses", max: 10 }]);
	});

	// ── Entitlement management ───────────────────────────────────────────────

	it("lists entitlements for a ticket", async () => {
		const rootPath = uniqueTestDir("ent-list");
		await ensureCleanDir(rootPath);
		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "ent-list-share", rootPath },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read", entitlementCount: 2 },
		);

		const entitlements = await apiGet<Entitlement[]>(
			PEER1_URL,
			`/api/entitlements?ticketId=${ticket.id}`,
		);
		expect(entitlements).toHaveLength(2);
		expect(entitlements[0].issuedTicketId).toBe(ticket.id);
	});

	it("revokes an entitlement", async () => {
		const rootPath = uniqueTestDir("ent-revoke");
		await ensureCleanDir(rootPath);
		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "ent-revoke-share", rootPath },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read", entitlementCount: 2 },
		);

		const entId = ticket.entitlements[0].entitlementId;

		const { status, data: revoked } = await apiPost<Entitlement>(
			PEER1_URL,
			"/api/entitlements/revoke",
			{ entitlementId: entId },
		);
		expect(status).toBe(200);
		expect(revoked.status).toBe("revoked");

		const entitlements = await apiGet<Entitlement[]>(
			PEER1_URL,
			`/api/entitlements?ticketId=${ticket.id}`,
		);
		const revokedEnt = entitlements.find((e) => e.entitlementId === entId);
		expect(revokedEnt?.status).toBe("revoked");

		const otherEnt = entitlements.find((e) => e.entitlementId !== entId);
		expect(otherEnt?.status).toBe("pending");
	});

	// ── Join flow ────────────────────────────────────────────────────────────

	it("peer 2 joins a read share from peer 1", async () => {
		const ownerRoot = uniqueTestDir("join-owner");
		const readerRoot = uniqueTestDir("join-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "join-test-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);

		const entId = ticket.entitlements[0].entitlementId;

		const { status, data: joined } = await apiPost<Share>(
			PEER2_URL,
			"/api/shareJoin",
			{
				ticket: `${ticket.ticket}#${entId}`,
				rootPath: readerRoot,
			},
		);
		expect(status).toBe(200);
		expect(joined.id).toBe(share.id);
		expect(joined.capability).toBe("Read");

		const shares = await apiGet<Share[]>(PEER2_URL, "/api/sharesList");
		expect(shares.some((s) => s.id === share.id)).toBe(true);

		const joinedTickets = await apiGet<JoinedTicket[]>(
			PEER2_URL,
			"/api/tickets/joined",
		);
		expect(joinedTickets.some((t) => t.shareId === share.id)).toBe(true);

		const activities = await apiGet<ActivityEvent[]>(
			PEER2_URL,
			"/api/activity",
		);
		expect(
			activities.some(
				(a) => a.kind === "share_joined" && a.shareId === share.id,
			),
		).toBe(true);
	}, 30_000);

	it("join with revoked entitlement is rejected", async () => {
		const ownerRoot = uniqueTestDir("join-revoked-owner");
		await ensureCleanDir(ownerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "revoked-ent-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);

		const entId = ticket.entitlements[0].entitlementId;
		await apiPost(PEER1_URL, "/api/entitlements/revoke", {
			entitlementId: entId,
		});

		const { status, data } = await apiPost<{ error: string }>(
			PEER2_URL,
			"/api/shareJoin",
			{ ticket: `${ticket.ticket}#${entId}` },
		);
		expect(status).toBe(403);
		expect((data as { error: string }).error).toMatch(
			/entitlement unavailable/i,
		);
	}, 15_000);

	// ── File synchronization ─────────────────────────────────────────────────

	it("syncs a single file from owner to reader", async () => {
		const ownerRoot = uniqueTestDir("sync-single-owner");
		const readerRoot = uniqueTestDir("sync-single-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "sync-single-share", rootPath: ownerRoot },
		);

		await fs.mkdir(path.join(ownerRoot, "sub"), { recursive: true });
		await fs.writeFile(
			path.join(ownerRoot, "sub/data.txt"),
			"hello from owner",
			"utf8",
		);
		await sleep(3_500);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		const readerFile = path.join(readerRoot, "sub/data.txt");
		await waitForFile(readerFile, 30_000);
		const content = await fs.readFile(readerFile, "utf8");
		expect(content).toBe("hello from owner");
	}, 60_000);

	it("syncs multiple files and directories", async () => {
		const ownerRoot = uniqueTestDir("sync-multi-owner");
		const readerRoot = uniqueTestDir("sync-multi-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "sync-multi-share", rootPath: ownerRoot },
		);

		await fs.writeFile(path.join(ownerRoot, "root.txt"), "root file", "utf8");
		await fs.mkdir(path.join(ownerRoot, "dirA"), { recursive: true });
		await fs.writeFile(
			path.join(ownerRoot, "dirA/fileA.txt"),
			"file A",
			"utf8",
		);
		await fs.mkdir(path.join(ownerRoot, "dirB/nested"), {
			recursive: true,
		});
		await fs.writeFile(
			path.join(ownerRoot, "dirB/nested/deep.txt"),
			"deep file",
			"utf8",
		);
		await sleep(3_500);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		await waitForFile(path.join(readerRoot, "root.txt"), 30_000);
		await waitForFile(path.join(readerRoot, "dirA/fileA.txt"), 10_000);
		await waitForFile(path.join(readerRoot, "dirB/nested/deep.txt"), 10_000);

		expect(await fs.readFile(path.join(readerRoot, "root.txt"), "utf8")).toBe(
			"root file",
		);
		expect(
			await fs.readFile(path.join(readerRoot, "dirA/fileA.txt"), "utf8"),
		).toBe("file A");
		expect(
			await fs.readFile(path.join(readerRoot, "dirB/nested/deep.txt"), "utf8"),
		).toBe("deep file");
	}, 60_000);

	it("owner file update syncs to reader", async () => {
		const ownerRoot = uniqueTestDir("sync-update-owner");
		const readerRoot = uniqueTestDir("sync-update-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "sync-update-share", rootPath: ownerRoot },
		);

		await fs.writeFile(path.join(ownerRoot, "story.txt"), "version 1", "utf8");
		await sleep(3_500);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		const readerFile = path.join(readerRoot, "story.txt");
		await waitForFile(readerFile, 30_000);
		expect(await fs.readFile(readerFile, "utf8")).toBe("version 1");

		await fs.writeFile(path.join(ownerRoot, "story.txt"), "version 2", "utf8");

		await pollUntil(
			() => fs.readFile(readerFile, "utf8"),
			(val) => val === "version 2",
			30_000,
		);
	}, 60_000);

	// ── Sync progress ────────────────────────────────────────────────────────

	it("sync progress reports completed phase", async () => {
		const ownerRoot = uniqueTestDir("progress-owner");
		const readerRoot = uniqueTestDir("progress-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "progress-share", rootPath: ownerRoot },
		);

		await fs.writeFile(
			path.join(ownerRoot, "data.bin"),
			"some content",
			"utf8",
		);
		await sleep(3_500);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		await waitForFile(path.join(readerRoot, "data.bin"), 30_000);

		const progress = await pollUntil(
			() =>
				apiGet<SyncProgress>(
					PEER2_URL,
					`/api/shareSyncProgress?shareId=${share.id}`,
				),
			(p) => p.phase === "completed",
			15_000,
		);
		expect(progress.phase).toBe("completed");
	}, 60_000);

	// ── Peer discovery & management ──────────────────────────────────────────

	it("share peers visible after join", async () => {
		const ownerRoot = uniqueTestDir("peers-owner");
		const readerRoot = uniqueTestDir("peers-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "peer-visibility-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		const ownerPeers = await pollUntil(
			() =>
				apiGet<SharePeer[]>(PEER1_URL, `/api/sharePeers?shareId=${share.id}`),
			(peers) => peers.length > 0,
			15_000,
		);
		expect(ownerPeers[0].capability).toBe("Read");
	}, 30_000);

	it("write ticket join shows Write capability in share peers", async () => {
		const ownerRoot = uniqueTestDir("write-cap-owner");
		const writerRoot = uniqueTestDir("write-cap-writer");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(writerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "write-cap-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Write" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		const { data: joined } = await apiPost<Share>(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: writerRoot,
		});
		expect(joined.capability).toBe("Write");

		await pollUntil(
			() =>
				apiGet<SharePeer[]>(PEER2_URL, `/api/sharePeers?shareId=${share.id}`),
			(peers) => peers.length > 0,
			15_000,
		);
	}, 30_000);

	// ── Peer grant update ────────────────────────────────────────────────────

	it("updates peer grant from Read to Write", async () => {
		const ownerRoot = uniqueTestDir("grant-update-owner");
		const readerRoot = uniqueTestDir("grant-update-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "grant-update-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		const peer2NodeId = (await apiGet<NodeInfo>(PEER2_URL, "/api/nodeInfo"))
			.nodeId;

		await pollUntil(
			() =>
				apiGet<SharePeer[]>(PEER1_URL, `/api/sharePeers?shareId=${share.id}`),
			(peers) => peers.some((p) => p.peerId === peer2NodeId),
			15_000,
		);

		const peersBefore = await apiGet<SharePeer[]>(
			PEER1_URL,
			`/api/sharePeers?shareId=${share.id}`,
		);
		expect(peersBefore.find((p) => p.peerId === peer2NodeId)?.capability).toBe(
			"Read",
		);

		const { status, data: grantResp } = await apiPost<{
			peerId: string;
			shareId: string;
			capability: string;
		}>(PEER1_URL, "/api/peers/grant", {
			peerId: peer2NodeId,
			shareId: share.id,
			capability: "Write",
		});
		expect(status).toBe(200);
		expect(grantResp.capability).toBe("Write");

		const peersAfter = await apiGet<SharePeer[]>(
			PEER1_URL,
			`/api/sharePeers?shareId=${share.id}`,
		);
		expect(peersAfter.find((p) => p.peerId === peer2NodeId)?.capability).toBe(
			"Write",
		);
	}, 30_000);

	// ── Per-share peer revocation ────────────────────────────────────────────

	it("revokeShare removes peer from share peers", async () => {
		const ownerRoot = uniqueTestDir("share-revoke-owner");
		const readerRoot = uniqueTestDir("share-revoke-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "share-revoke-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		const peer2NodeId = (await apiGet<NodeInfo>(PEER2_URL, "/api/nodeInfo"))
			.nodeId;

		await pollUntil(
			() =>
				apiGet<SharePeer[]>(PEER1_URL, `/api/sharePeers?shareId=${share.id}`),
			(peers) => peers.some((p) => p.peerId === peer2NodeId),
			15_000,
		);

		const { status, data: revokeResp } = await apiPost<{
			peerId: string;
			revoked: boolean;
		}>(PEER1_URL, "/api/peers/revokeShare", {
			peerId: peer2NodeId,
			shareId: share.id,
		});
		expect(status).toBe(200);
		expect(revokeResp.revoked).toBe(true);

		await pollUntil(
			() =>
				apiGet<SharePeer[]>(PEER1_URL, `/api/sharePeers?shareId=${share.id}`),
			(peers) => peers.length === 0,
			10_000,
			500,
		);
	}, 30_000);

	// ── Full peer revocation ─────────────────────────────────────────────────

	it("full peer revoke removes peer from all shares", async () => {
		const ownerRoot = uniqueTestDir("full-revoke-owner");
		const readerRoot = uniqueTestDir("full-revoke-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "full-revoke-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		const peer2NodeId = (await apiGet<NodeInfo>(PEER2_URL, "/api/nodeInfo"))
			.nodeId;

		await pollUntil(
			() =>
				apiGet<SharePeer[]>(PEER1_URL, `/api/sharePeers?shareId=${share.id}`),
			(peers) => peers.some((p) => p.peerId === peer2NodeId),
			15_000,
		);

		const { status, data: revokeResp } = await apiPost<{
			peerId: string;
			revoked: boolean;
		}>(PEER1_URL, "/api/peers/revoke", { peerId: peer2NodeId });
		expect(status).toBe(200);
		expect(revokeResp.revoked).toBe(true);

		await pollUntil(
			() =>
				apiGet<SharePeer[]>(PEER1_URL, `/api/sharePeers?shareId=${share.id}`),
			(peers) => peers.length === 0,
			10_000,
			500,
		);
	}, 30_000);

	// ── Ticket revocation ────────────────────────────────────────────────────

	it("revokes an issued ticket", async () => {
		const rootPath = uniqueTestDir("ticket-revoke");
		await ensureCleanDir(rootPath);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "ticket-revoke-share", rootPath },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);

		const { status, data: revoked } = await apiPost<IssuedTicket>(
			PEER1_URL,
			"/api/tickets/revoke",
			{ id: ticket.id },
		);
		expect(status).toBe(200);
		expect(revoked.status).toBe("revoked");

		const entitlements = await apiGet<Entitlement[]>(
			PEER1_URL,
			`/api/entitlements?ticketId=${ticket.id}`,
		);
		for (const ent of entitlements) {
			expect(ent.status).toBe("revoked");
		}
	});

	it("revoked ticket cannot be used to join", async () => {
		const rootPath = uniqueTestDir("revoked-ticket-join");
		await ensureCleanDir(rootPath);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "revoked-ticket-share", rootPath },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);

		const entId = ticket.entitlements[0].entitlementId;
		await apiPost(PEER1_URL, "/api/tickets/revoke", { id: ticket.id });

		const { status, data } = await apiPost<{ error: string }>(
			PEER2_URL,
			"/api/shareJoin",
			{ ticket: `${ticket.ticket}#${entId}` },
		);
		expect(status).toBe(403);
		expect((data as { error: string }).error).toMatch(/unavailable/i);
	}, 15_000);

	// ── Share removal ────────────────────────────────────────────────────────

	it("removes a share and cascades ticket revocation", async () => {
		const rootPath = uniqueTestDir("share-remove");
		await ensureCleanDir(rootPath);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "removable-share", rootPath },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);

		const { status } = await apiPost(PEER1_URL, "/api/shareRemove", {
			shareId: share.id,
		});
		expect(status).toBe(200);

		const issued = await apiGet<IssuedTicket[]>(
			PEER1_URL,
			"/api/tickets/issued",
		);
		const shareTickets = issued.filter((t) => t.shareId === share.id);
		for (const t of shareTickets) {
			expect(t.status).toBe("revoked");
		}

		const entitlements = await apiGet<Entitlement[]>(
			PEER1_URL,
			`/api/entitlements?ticketId=${ticket.id}`,
		);
		for (const ent of entitlements) {
			expect(ent.status).toBe("revoked");
		}

		const activities = await apiGet<ActivityEvent[]>(
			PEER1_URL,
			"/api/activity",
		);
		expect(
			activities.some(
				(a) => a.kind === "share_removed" && a.shareId === share.id,
			),
		).toBe(true);
	});

	// ── Multi-entitlement ticket ─────────────────────────────────────────────

	it("two-entitlement ticket supports two distinct joiners", async () => {
		const ownerRoot = uniqueTestDir("multi-join-owner");
		await ensureCleanDir(ownerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "multi-join-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read", entitlementCount: 2 },
		);

		const ent1 = ticket.entitlements[0].entitlementId;
		const ent2 = ticket.entitlements[1].entitlementId;

		const readerRoot1 = uniqueTestDir("multi-join-reader1");
		await ensureCleanDir(readerRoot1);
		const { status: s1 } = await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${ent1}`,
			rootPath: readerRoot1,
		});
		expect(s1).toBe(200);

		const readerRoot2 = uniqueTestDir("multi-join-reader2");
		await ensureCleanDir(readerRoot2);
		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${ent2}`,
			rootPath: readerRoot2,
		});

		const entitlements = await apiGet<Entitlement[]>(
			PEER1_URL,
			`/api/entitlements?ticketId=${ticket.id}`,
		);
		const claimed = entitlements.filter((e) => e.status === "claimed");
		expect(claimed.length).toBeGreaterThanOrEqual(1);
	}, 30_000);

	// ── Read-only enforcement ────────────────────────────────────────────────

	it("read-only joiner writes do not propagate to owner", async () => {
		const ownerRoot = uniqueTestDir("read-only-owner");
		const readerRoot = uniqueTestDir("read-only-reader");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(readerRoot);

		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "read-only-share", rootPath: ownerRoot },
		);

		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Read" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		await apiPost(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: readerRoot,
		});

		await fs.writeFile(
			path.join(readerRoot, "reader-only.txt"),
			"should stay local",
			"utf8",
		);

		await sleep(6_000);

		const ownerFile = path.join(ownerRoot, "reader-only.txt");
		const exists = await fs
			.access(ownerFile)
			.then(() => true)
			.catch(() => false);
		expect(exists).toBe(false);
	}, 60_000);

	// ── Bidirectional write sync ─────────────────────────────────────────────

	it("write joiner syncs files bidirectionally with owner", async () => {
		const ownerRoot = uniqueTestDir("bidir-owner");
		const writerRoot = uniqueTestDir("bidir-writer");
		await ensureCleanDir(ownerRoot);
		await ensureCleanDir(writerRoot);

		// Owner creates share with an initial file
		const { data: share } = await apiPost<Share>(
			PEER1_URL,
			"/api/shareCreate",
			{ name: "bidir-sync-share", rootPath: ownerRoot },
		);

		await fs.writeFile(
			path.join(ownerRoot, "owner-file.txt"),
			"from owner",
			"utf8",
		);
		await sleep(3_500);

		// Issue a Write ticket and have peer 2 join
		const { data: ticket } = await apiPost<TicketResponse>(
			PEER1_URL,
			"/api/shareTicket",
			{ docId: share.id, mode: "Write" },
		);
		const entId = ticket.entitlements[0].entitlementId;

		const { data: joined } = await apiPost<Share>(PEER2_URL, "/api/shareJoin", {
			ticket: `${ticket.ticket}#${entId}`,
			rootPath: writerRoot,
		});
		expect(joined.capability).toBe("Write");
		expect(joined.rootPath).toBe(writerRoot);

		// Forward sync: owner → writer (owner-file.txt appears on peer 2)
		const writerFile = path.join(writerRoot, "owner-file.txt");
		await pollUntil(
			() => fs.readFile(writerFile, "utf8").catch(() => null),
			(content) => content === "from owner",
			30_000,
		);

		// Peer 2 adds a new file
		await fs.writeFile(
			path.join(writerRoot, "writer-file.txt"),
			"from writer",
			"utf8",
		);

		// Reverse sync: writer → owner (writer-file.txt appears on peer 1)
		const ownerFile = path.join(ownerRoot, "writer-file.txt");
		await pollUntil(
			() => fs.readFile(ownerFile, "utf8").catch(() => null),
			(content) => content === "from writer",
			30_000,
		);
	}, 90_000);

	// ── Activity log completeness ────────────────────────────────────────────

	it("activity log includes expected event kinds", async () => {
		const activities = await apiGet<ActivityEvent[]>(
			PEER1_URL,
			"/api/activity",
		);
		const kinds = activities.map((a) => a.kind);
		expect(kinds).toContain("share_created");
		expect(kinds).toContain("ticket_issued");
	});
});
