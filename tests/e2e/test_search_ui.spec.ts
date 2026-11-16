/// <reference types="node" />
import { type ChildProcess, spawn } from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import { expect, test } from "@playwright/test";
import {
	APP_TITLE_PATTERN,
	DIALOG_CLOSE,
	E2E_ADMIN_TOKEN,
	E2E_PEER_WEB_PORT,
	E2E_WEB_PORT,
	adminAuthHeaders,
	createShareViaModal,
	ensureCleanDir,
	joinShareViaModal,
	makeTestDir,
	openShareDetails,
	seedAdminToken,
	waitForFile,
	waitForPublishedPath,
	waitForSharesReady,
} from "./test_search_ui.helpers.ts";
import { E2E_TIMEOUTS } from "./e2eTimeouts.ts";

type PeerConfig = {
	name: string;
	webPort: number;
	backendPort: number;
	irohDataDir: string;
};

async function sleep(ms: number) {
	await new Promise((r) => setTimeout(r, ms));
}

async function waitFor(condition: () => Promise<boolean>, timeoutMs: number) {
	const start = Date.now();
	while (Date.now() - start < timeoutMs) {
		if (await condition()) return;
		await sleep(250);
	}
	throw new Error(
		`Timed out after ${timeoutMs}ms waiting for peer servers to become ready`,
	);
}

async function httpOk(url: string) {
	try {
		const res = await fetch(url, { headers: adminAuthHeaders() });
		return res.ok;
	} catch {
		return false;
	}
}

async function disableQueryCacheFor(
	page: import("@playwright/test").Page,
	queryKey: unknown[],
) {
	await page.evaluate(async (key) => {
		const tools = (
			window as Window & {
				__KINHIVE_TEST_TOOLS__?: {
					setQueryCachePolicy: (
						queryKey: readonly unknown[],
						options: { staleTime?: number; retry?: number },
					) => void;
				};
			}
		).__KINHIVE_TEST_TOOLS__;
		if (!tools) {
			return;
		}
		tools.setQueryCachePolicy(key as readonly unknown[], {
			staleTime: 0,
			retry: 0,
		});
	}, queryKey);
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
		stdio: "inherit",
		detached: true,
	});
	if (!child.pid)
		throw new Error(`Failed to start: ${command} ${args.join(" ")}`);
	child.unref();
	return child;
}

function killProcessGroup(pid: number, signal: NodeJS.Signals) {
	// On POSIX, negative PID targets the process group (requires detached: true).
	process.kill(-pid, signal);
}

const peers: PeerConfig[] = [
	{
		name: "peer1",
		webPort: E2E_WEB_PORT,
		backendPort: 46816,
		irohDataDir: ".data/iroh-test-peer1",
	},
	{
		name: "peer2",
		webPort: E2E_PEER_WEB_PORT,
		backendPort: 46817,
		irohDataDir: ".data/iroh-test-peer2",
	},
];

const peerBaseURL = (peer: PeerConfig) => `http://localhost:${peer.webPort}`;
const peer2BaseURL = `http://localhost:${E2E_PEER_WEB_PORT}`;

const testDataRoot = path.resolve(".data/playwright-e2e");
const uniqueTestDir = (name: string) => makeTestDir(testDataRoot, name);

// Use the pre-built release binary when available (pnpm run test:e2e always
// builds first).  Falls back to `cargo run` for direct `playwright test` usage.
const BACKEND_RELEASE_BIN = path.resolve("target/release/kinhive-backend");
async function resolveBackendCommand(): Promise<[string, string[]]> {
	try {
		await fs.access(BACKEND_RELEASE_BIN);
		return [BACKEND_RELEASE_BIN, []];
	} catch {
		return ["cargo", ["run", "--manifest-path", "packages/backend/Cargo.toml"]];
	}
}

let peerChildren: ChildProcess[] = [];

test.beforeAll(async () => {
	await fs.mkdir(".data", { recursive: true });
	await fs.mkdir(testDataRoot, { recursive: true });

	// Ensure deterministic state per run.
	await Promise.all(
		peers.map((p) => fs.rm(p.irohDataDir, { recursive: true, force: true })),
	);

	const [backendBin, backendArgs] = await resolveBackendCommand();

	try {
		for (const p of peers) {
			peerChildren.push(
				spawnDetached(backendBin, backendArgs, ".", {
					NODE_ENV: "test",
					BACKEND_STATS_PORT: String(p.backendPort),
					BACKEND_ADMIN_TOKEN: E2E_ADMIN_TOKEN,
					IROH_DATA_DIR: p.irohDataDir,
				}),
			);
			peerChildren.push(
				spawnDetached("node", ["src/server.mts"], "packages/web", {
					NODE_ENV: "test",
					WEB_PORT: String(p.webPort),
					BACKEND_STATS_PORT: String(p.backendPort),
				}),
			);
		}

		// Wait for both peers to be ready via the web proxy -> backend.
		await waitFor(
			async () =>
				(
					await Promise.all(
						peers.map((peer) => httpOk(`${peerBaseURL(peer)}/api/nodeInfo`)),
					)
				).every(Boolean),
			E2E_TIMEOUTS.peerServersReady,
		);
	} catch (e) {
		// Best-effort cleanup if startup fails.
		for (const c of peerChildren) {
			if (c.pid) {
				try {
					killProcessGroup(c.pid, "SIGTERM");
				} catch {
					// ignore
				}
			}
		}
		throw e;
	}
});

test.afterAll(async () => {
	for (const c of peerChildren) {
		if (c.pid) {
			try {
				killProcessGroup(c.pid, "SIGTERM");
			} catch {
				// ignore
			}
		}
	}
	await sleep(750);
	for (const c of peerChildren) {
		if (c.pid) {
			try {
				killProcessGroup(c.pid, "SIGKILL");
			} catch {
				// ignore
			}
		}
	}
	peerChildren = [];
});

test.beforeEach(async ({ context }) => {
	await seedAdminToken(context);
});

// Dedicated title smoke test — all other tests omit this check so it doesn't
// repeat across every scenario.
test("loads with the correct page title", async ({ page }) => {
	await page.goto("/");
	await expect(page).toHaveTitle(APP_TITLE_PATTERN);
});

// The gate is the one screen a token-less browser reaches, so it gets its own
// context: no seeded token, a deliberate 401, and the one-shot rejection notice.
test("admin token gate submits on Enter and reports a rejected token", async ({
	browser,
}) => {
	const context = await browser.newContext({ baseURL: peerBaseURL(peers[0]) });
	const page = await context.newPage();
	try {
		await page.goto("/");
		await expect(
			page.getByRole("heading", { name: "Wymagany token administratora" }),
		).toBeVisible({ timeout: E2E_TIMEOUTS.adminGate });

		const field = page.getByLabel("Token administratora");
		await field.fill("definitely-wrong-token");
		await field.press("Enter");

		await expect(page.getByRole("alert")).toContainText(
			"Ten token został odrzucony",
			{ timeout: E2E_TIMEOUTS.adminGate },
		);
	} finally {
		await context.close();
	}
});

test("create share and generate ticket", async ({ page }) => {
	await page.goto("/");
	await page.getByRole("button", { name: "Moje foldery" }).click();

	await waitForSharesReady(page);

	const shareName = `Test Share ${Date.now()}`;
	const shareRoot = uniqueTestDir("create-share");
	await ensureCleanDir(shareRoot);
	await createShareViaModal(page, shareName, shareRoot);
	await openShareDetails(page, shareName);

	await page.getByRole("button", { name: "Utwórz link" }).click();
	const ticketTextarea = page.locator(
		'textarea[placeholder="Utworzony link pojawi się tutaj."]',
	);
	await expect(ticketTextarea).toBeVisible();
	await expect(ticketTextarea).not.toHaveValue("", {
		timeout: E2E_TIMEOUTS.ticketTextarea,
	});
});

test("join via ticket between two peers", async ({ page, context }) => {
	test.setTimeout(E2E_TIMEOUTS.pageJoinTicket);
	await page.goto("/");
	await page.getByRole("button", { name: "Moje foldery" }).click();

	await waitForSharesReady(page);

	const shareName = `Join Ticket Share ${Date.now()}`;
	const shareRoot = uniqueTestDir("join-owner");
	await ensureCleanDir(shareRoot);
	await createShareViaModal(page, shareName, shareRoot);

	await openShareDetails(page, shareName);

	const folderIdCardText = await page
		.getByText("ID folderu")
		.locator("..")
		.innerText();
	const shareId = folderIdCardText.match(/[a-f0-9]{64}/)?.[0];
	if (!shareId) throw new Error("Failed to read Folder ID from details view");

	await page.getByRole("button", { name: "Utwórz link" }).click();
	const ticketTextarea = page.locator(
		'textarea[placeholder="Utworzony link pojawi się tutaj."]',
	);
	await expect(ticketTextarea).toBeVisible();
	await expect(ticketTextarea).not.toHaveValue("", {
		timeout: E2E_TIMEOUTS.ticketTextarea,
	});
	const ticketFull = await ticketTextarea.inputValue();

	// Join from a separate peer (second web server on a different port).
	const peer2 = await context.newPage();
	await peer2.goto(`${peer2BaseURL}/`);
	await peer2.getByRole("button", { name: "Moje foldery" }).click();
	await waitForSharesReady(peer2);

	const joinRes = await peer2.request.post(
		`${peer2BaseURL}/api/invites/redeem`,
		{
			headers: adminAuthHeaders(),
			data: { invite: ticketFull },
		},
	);
	const joinJson = (await joinRes.json()) as { id?: string } | null;
	if (!joinRes.ok()) {
		throw new Error(`Join failed: ${JSON.stringify(joinJson)}`);
	}
	if (!joinJson || joinJson.id !== shareId) {
		throw new Error(
			`Join returned unexpected id: ${joinJson?.id ?? "missing"}`,
		);
	}
	async function peer2HasShareId() {
		const res = await peer2.request.get(`${peer2BaseURL}/api/sharesList`, {
			headers: adminAuthHeaders(),
		});
		const shares = (await res.json()) as unknown;
		if (!Array.isArray(shares)) return false;
		return shares.some((s) => {
			if (typeof s !== "object" || s === null) {
				return false;
			}
			return (s as { id?: string }).id === shareId;
		});
	}
	await expect
		.poll(async () => ((await peer2HasShareId()) ? "joined" : "pending"), {
			timeout: E2E_TIMEOUTS.pageJoinTicket,
			intervals: [250, 500, 1000],
		})
		.toBe("joined");
});

test("syncs a file from peer one into peer two", async ({ page, context }) => {
	test.setTimeout(E2E_TIMEOUTS.pageSyncFile);

	const ownerRoot = uniqueTestDir("sync-owner");
	const readerRoot = uniqueTestDir("sync-reader");
	await ensureCleanDir(ownerRoot);
	await ensureCleanDir(readerRoot);

	await page.goto("/");
	await page.getByRole("button", { name: "Moje foldery" }).click();
	await waitForSharesReady(page);

	const shareName = `Sync Share ${Date.now()}`;
	await createShareViaModal(page, shareName, ownerRoot);

	await openShareDetails(page, shareName);
	const folderIdCardText = await page
		.getByText("ID folderu")
		.locator("..")
		.innerText();
	const shareId = folderIdCardText.match(/[a-f0-9]{64}/)?.[0];
	if (!shareId) throw new Error("Failed to read Folder ID from details view");

	const relativeFilePath = "nested/hello.txt";
	const ownerFilePath = path.join(ownerRoot, relativeFilePath);
	const readerFilePath = path.join(readerRoot, relativeFilePath);
	await fs.mkdir(path.dirname(ownerFilePath), { recursive: true });
	await fs.writeFile(ownerFilePath, "hello from peer one", "utf8");

	// Wait for the watcher to publish the file rather than guessing how long
	// ingestion takes: a ticket issued before the manifest carries the path
	// sends the reader waiting for content nobody published.
	await waitForPublishedPath(
		page,
		shareId,
		relativeFilePath,
		E2E_TIMEOUTS.fileSyncWait,
	);

	await page.getByRole("button", { name: "Utwórz link" }).click();
	const ticketTextarea = page.locator(
		'textarea[placeholder="Utworzony link pojawi się tutaj."]',
	);
	await expect(ticketTextarea).not.toHaveValue("", {
		timeout: E2E_TIMEOUTS.ticketTextarea,
	});
	const ticket = await ticketTextarea.inputValue();

	const peer2 = await context.newPage();
	await peer2.goto(`${peer2BaseURL}/`);
	await joinShareViaModal(peer2, ticket, readerRoot);
	await expect(
		peer2.getByRole("heading", { name: "Udostępnione mi" }),
	).toBeVisible();

	await waitForFile(readerFilePath, E2E_TIMEOUTS.fileSyncWait);
	await expect
		.poll(() => fs.readFile(readerFilePath, "utf8"), {
			timeout: E2E_TIMEOUTS.pageSyncFile,
		})
		.toBe("hello from peer one");
	await peer2.close();
});

test("shows frontend error banner when shares list fails", async ({ page }) => {
	await page.route("**/api/sharesList", async (route) => {
		await route.fulfill({
			status: 500,
			contentType: "text/plain",
			body: "forced shares list failure",
		});
	});

	await page.goto("/");
	await expect(page.getByText(/API Error:/)).toBeVisible();
	await expect(page.getByText(/forced shares list failure/)).toBeVisible();
});

test("opens and closes share details modal", async ({ page }) => {
	await page.goto("/");
	await page.getByRole("button", { name: "Moje foldery" }).click();

	await waitForSharesReady(page);

	const shareName = `Modal Share ${Date.now()}`;
	const shareRoot = uniqueTestDir("details-share");
	await ensureCleanDir(shareRoot);
	await createShareViaModal(page, shareName, shareRoot);

	await openShareDetails(page, shareName);
	await expect(page.getByText("ID folderu")).toBeVisible();

	await page.getByRole("button", { name: DIALOG_CLOSE }).click();
	await expect(page.getByText("ID folderu")).not.toBeVisible();
});

test("switches workspace tabs and renders each pane", async ({ page }) => {
	await page.goto("/");

	await page.getByRole("button", { name: "Przegląd" }).click();
	await expect(
		page.getByRole("heading", { name: "To urządzenie" }),
	).toBeVisible();

	await page.getByRole("button", { name: "Zaproszenia" }).click();
	await expect(
		page.getByRole("heading", { name: "Aktywne zaproszenia" }),
	).toBeVisible();

	await page.getByRole("button", { name: "Osoby z dostępem" }).click();
	await expect(
		page.getByRole("heading", { name: "Osoby z dostępem" }),
	).toBeVisible();

	await page.getByRole("button", { name: "Lokalizacje" }).click();
	await expect(
		page.getByRole("heading", { name: "Lokalizacje" }),
	).toBeVisible();
});

test("opens and closes join-ticket modal", async ({ page }) => {
	await page.goto("/");

	await page.getByRole("button", { name: "Dodaj z linku" }).click();
	await expect(
		page.getByRole("heading", { name: "Dodaj folder z linku" }),
	).toBeVisible();
	await expect(page.getByPlaceholder("Wklej link zaproszenia")).toBeVisible();
	await expect(page.getByPlaceholder("/data/sync/incoming")).toBeVisible();

	await page.getByRole("button", { name: "Anuluj" }).click();
	await expect(
		page.getByRole("heading", { name: "Dodaj folder z linku" }),
	).not.toBeVisible();
});

test("renders mount inventory from mounts API", async ({ page }) => {
	const mockedRwTarget = "/__pw_mount_rw";
	const mockedRoTarget = "/__pw_mount_ro";

	await page.route("**/api/mounts", async (route) => {
		await route.fulfill({
			status: 200,
			contentType: "application/json",
			body: JSON.stringify([
				{
					source: "/dev/vdb1",
					target: mockedRwTarget,
					fsType: "ext4",
					isReadOnly: false,
					isDirectory: true,
				},
				{
					source: "/dev/vdc1",
					target: mockedRoTarget,
					fsType: "ext4",
					isReadOnly: true,
					isDirectory: true,
				},
			]),
		});
	});

	const mountsResponse = page.waitForResponse(
		(resp) => resp.url().includes("/api/mounts") && resp.status() === 200,
	);
	await page.goto("/");
	await mountsResponse;
	await page.getByRole("button", { name: "Lokalizacje" }).click();

	await expect(page.getByText(mockedRwTarget)).toBeVisible();
	await expect(page.getByText(mockedRoTarget)).toBeVisible();

	const rwRow = page.locator(".action-row", { hasText: mockedRwTarget });
	const roRow = page.locator(".action-row", { hasText: mockedRoTarget });
	await expect(rwRow.getByText("RW", { exact: true })).toBeVisible();
	await expect(roRow.getByText("RO", { exact: true })).toBeVisible();
});

test("blocks share creation on unsupported system mount", async ({ page }) => {
	await page.goto("/");
	await page.getByRole("button", { name: "Moje foldery" }).click();

	const shareName = `Invalid Root Share ${Date.now()}`;
	await page.getByRole("button", { name: "Udostępnij folder" }).click();
	await page.getByLabel("Nazwa").fill(shareName);
	await page.getByLabel("Folder na tym urządzeniu").fill("/proc");
	await page.getByRole("button", { name: "Udostępnij", exact: true }).click();

	await expect(page.getByText(/invalid rootPath/i)).toBeVisible();
	await expect(
		page.getByRole("heading", { name: shareName }),
	).not.toBeVisible();
});

test("blocks join when destination is on read-only mount", async ({ page }) => {
	const mockedRoTarget = "/__pw_mount_ro";

	await page.route("**/api/mounts", async (route) => {
		await route.fulfill({
			status: 200,
			contentType: "application/json",
			body: JSON.stringify([
				{
					source: "/dev/vdc1",
					target: mockedRoTarget,
					fsType: "ext4",
					isReadOnly: true,
					isDirectory: true,
				},
			]),
		});
	});

	await page.goto("/");
	await page.getByRole("button", { name: "Dodaj z linku" }).click();
	await page
		.getByPlaceholder("Wklej link zaproszenia")
		.fill("fake-ticket-value");
	await page
		.getByPlaceholder("/data/sync/incoming")
		.fill(`${mockedRoTarget}/sync-target`);
	await page.getByRole("button", { name: "Dodaj", exact: true }).click();

	await expect(
		page.getByText(/Nie można synchronizować do lokalizacji tylko do odczytu/),
	).toBeVisible();
});

test("renders peer sessions from peers API", async ({ page }) => {
	const namedPeerId =
		"abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678";
	const unnamedPeerId =
		"1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";

	await page.route("**/api/peers", async (route) => {
		await route.fulfill({
			status: 200,
			contentType: "application/json",
			body: JSON.stringify([
				{
					peerId: namedPeerId,
					displayName: "Laptop Ani",
					shareCount: 2,
					connectionPath: "unknown",
					syncState: "idle",
					transferDirection: "download",
				},
				{
					peerId: unnamedPeerId,
					shareCount: 3,
					connectionPath: "unknown",
					syncState: "idle",
					transferDirection: "download",
				},
			]),
		});
	});

	const peersResponse = page.waitForResponse(
		(resp) => resp.url().includes("/api/peers") && resp.status() === 200,
	);
	await page.goto("/");
	await peersResponse;
	await page.getByRole("button", { name: "Osoby z dostępem" }).click();

	// A named peer is titled with the operator's name, never the id.
	await expect(page.getByText("Laptop Ani")).toBeVisible();
	await expect(page.getByText(namedPeerId)).not.toBeVisible();
	await expect(page.getByText("2 udostępnienia")).toBeVisible();

	// An unnamed peer is titled with the short form of its id.
	await expect(page.getByText("1234567890...cdef")).toBeVisible();
	await expect(page.getByText(unnamedPeerId)).not.toBeVisible();
	await expect(page.getByText("3 udostępnienia")).toBeVisible();
});

test("revokes peer from peers tab", async ({ page }) => {
	let peerRevoked = false;
	let revokeCalls = 0;

	await page.route("**/api/peers", async (route) => {
		if (peerRevoked) {
			await route.fulfill({
				status: 200,
				contentType: "application/json",
				body: JSON.stringify([]),
			});
			return;
		}

		await route.fulfill({
			status: 200,
			contentType: "application/json",
			body: JSON.stringify([
				{
					peerId:
						"abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678",
					shareCount: 1,
					connectionPath: "unknown",
					syncState: "idle",
					transferDirection: "download",
				},
			]),
		});
	});

	await page.route("**/api/peers/revoke", async (route) => {
		revokeCalls += 1;
		peerRevoked = true;
		await route.fulfill({
			status: 200,
			contentType: "application/json",
			body: JSON.stringify({
				peerId:
					"abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678",
				revoked: true,
			}),
		});
	});

	await page.goto("/");
	await disableQueryCacheFor(page, ["peers", "list"]);
	await page.getByRole("button", { name: "Osoby z dostępem" }).click();
	await expect(page.getByText("1 udostępnienia")).toBeVisible();

	await page.getByRole("button", { name: "Odbierz dostęp" }).click();
	await expect.poll(() => revokeCalls).toBeGreaterThan(0);
	await expect.poll(() => peerRevoked).toBe(true);
	await expect(
		page.getByText("Nikt jeszcze nie jest połączony."),
	).toBeVisible();
});

test("shows and revokes peers in share details", async ({ page }) => {
	let peerRevoked = false;
	let revokeCalls = 0;

	await page.route("**/api/sharePeers**", async (route) => {
		if (peerRevoked) {
			await route.fulfill({
				status: 200,
				contentType: "application/json",
				body: JSON.stringify([]),
			});
			return;
		}

		await route.fulfill({
			status: 200,
			contentType: "application/json",
			body: JSON.stringify([
				{
					peerId:
						"abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678",
					capability: "Read",
					connectionPath: "unknown",
					syncState: "idle",
					transferDirection: "upload",
				},
			]),
		});
	});

	await page.route("**/api/peers/revokeShare", async (route) => {
		revokeCalls += 1;
		peerRevoked = true;
		await route.fulfill({
			status: 200,
			contentType: "application/json",
			body: JSON.stringify({
				peerId:
					"abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678abcd1234efgh5678",
				revoked: true,
			}),
		});
	});

	await page.goto("/");
	await disableQueryCacheFor(page, ["shares", "peers"]);
	await page.getByRole("button", { name: "Moje foldery" }).click();
	await waitForSharesReady(page);

	const shareName = `Share Peer Detail ${Date.now()}`;
	const shareRoot = uniqueTestDir("share-peers");
	await ensureCleanDir(shareRoot);
	await createShareViaModal(page, shareName, shareRoot);
	await openShareDetails(page, shareName);

	await expect(
		page.getByRole("dialog").getByText("Osoby z dostępem"),
	).toBeVisible();
	await expect(page.getByText(/Tylko podgląd · Gotowe/)).toBeVisible();
	await expect(page.getByText(/Łączenie… · Wysyłanie zmian/)).toBeVisible();
	await page.getByRole("button", { name: "Odbierz dostęp" }).first().click();
	await expect.poll(() => revokeCalls).toBeGreaterThan(0);
	await expect.poll(() => peerRevoked).toBe(true);
});
