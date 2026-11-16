/// <reference types="node" />
import fs from "node:fs/promises";
import path from "node:path";
import { expect, test } from "@playwright/test";
import {
	APP_TITLE_PATTERN,
	createShareViaModal,
	joinShareViaModal,
	openShareDetails,
	seedAdminToken,
	waitForFile,
	waitForPublishedPath,
	waitForSharesReady,
} from "./test_search_ui.helpers.ts";
import { E2E_TIMEOUTS } from "./e2eTimeouts.ts";

// ── Service URLs ──────────────────────────────────────────────────────────────
// Override via COMPOSE_PEER1_URL / COMPOSE_PEER2_URL (see compose-e2e.env).
// Default to localhost for local non-Docker runs; CI can still set explicit URLs.
// The compose network can override these with peer-1/peer-2 DNS names when needed.
const peer1Web =
	process.env.COMPOSE_PEER1_URL ??
	(process.env.CI === "true"
		? "http://peer-1-web:3000"
		: "http://localhost:3000");
const peer2Web =
	process.env.COMPOSE_PEER2_URL ??
	(process.env.CI === "true"
		? "http://peer-2-web:3002"
		: "http://localhost:3002");

// ── Bind-mount roots (host side) ─────────────────────────────────────────────────
// docker-compose.yml mounts:
//   ${PEER1_SHARED_DIR:-...}/peer-1-shared  →  /shared  (peer-1-backend)
//   ${PEER2_SYNC_DIR:-...}/peer-2-sync      →  /sync    (peer-2-backend)
// Override via PEER1_SHARED_DIR / PEER2_SYNC_DIR env vars (see compose-e2e.env).
// Playwright writes/reads these directly; no docker exec needed.
const peer1SharedRoot = path.resolve(
	process.env.PEER1_SHARED_DIR ?? ".data/compose-e2e/peer-1-shared",
);
const peer2SyncRoot = path.resolve(
	process.env.PEER2_SYNC_DIR ?? ".data/compose-e2e/peer-2-sync",
);

// Backend always runs inside Docker compose containers, so API paths must use
// the container mount points regardless of whether Playwright reaches them via
// localhost (port-forwarding) or Docker DNS names.
function ownerBackendPath(slug: string): string {
	return `/shared/${slug}`;
}

function readerBackendPath(slug: string): string {
	return `/sync/${slug}`;
}

// The backend container runs as uid 65532 while this spec runs as the host's
// uid, and both write into the same bind roots. `mode` alone is not enough:
// fs.mkdir applies the umask (022 on a CI runner), so a 0o777 request lands as
// 0755 and the container cannot create entries inside. Chmod explicitly.
async function mkdirForBoth(dir: string): Promise<void> {
	await fs.mkdir(dir, { recursive: true });
	await fs.chmod(dir, 0o777).catch((err: { code?: string }) => {
		// A directory left behind by an interrupted run is owned by the
		// container uid; the host cannot chmod it, and it does not need it.
		if (err.code !== "EPERM" && err.code !== "EACCES") throw err;
	});
}

test.beforeAll(async () => {
	await mkdirForBoth(peer1SharedRoot);
	await mkdirForBoth(peer2SyncRoot);
});

test.beforeEach(async ({ context }) => {
	await seedAdminToken(context);
});

test.afterAll(async () => {
	// Best-effort cleanup. Files the backend container (uid 65532) wrote are
	// owned by it, and a directory it created cannot be emptied by the host;
	// the CI `sudo rm -rf` step handles whatever is left behind.
	// Remove only the CONTENTS of each bind-mount root, never the root
	// directories themselves.  The compose stack holds the root's inode open via
	// bind-mount; deleting and re-creating the root would give the host a new
	// inode while the container keeps pointing to the old (empty) one.
	// The CI "Clean Up Compose Test Data" step removes everything with
	// `sudo rm -rf` only after `docker compose down`, so no mounts are active.
	const removeContents = async (dir: string): Promise<void> => {
		const entries = await fs.readdir(dir).catch(() => []);
		await Promise.all(
			entries.map((e) =>
				fs
					.rm(path.join(dir, e), { recursive: true, force: true })
					.catch(() => {}),
			),
		);
	};
	await removeContents(peer1SharedRoot);
	await removeContents(peer2SyncRoot);
});

test("compose: create folder and generate link @docker", async ({ page }) => {
	await page.goto(peer1Web);
	await expect(page).toHaveTitle(APP_TITLE_PATTERN);
	await page.getByRole("button", { name: "Moje foldery" }).click();
	await waitForSharesReady(page);

	// Create the share directory on the host; the container sees it as /shared/<slug>.
	const shareSlug = `compose-ticket-${Date.now()}`;
	await mkdirForBoth(path.join(peer1SharedRoot, shareSlug));

	await createShareViaModal(
		page,
		`Compose Ticket ${Date.now()}`,
		ownerBackendPath(shareSlug),
	);
	await openShareDetails(page);

	await page.getByRole("button", { name: "Utwórz link" }).click();
	const ticketTextarea = page.locator(
		'textarea[placeholder="Utworzony link pojawi się tutaj."]',
	);
	await expect(ticketTextarea).toBeVisible();
	await expect(ticketTextarea).not.toHaveValue("", {
		timeout: E2E_TIMEOUTS.ticketTextarea,
	});
});

test("compose: syncs a file from peer one into peer two @docker", async ({
	page,
	context,
}) => {
	test.setTimeout(E2E_TIMEOUTS.pageSyncFile);

	const shareSlug = `compose-sync-${Date.now()}`;
	const ownerDir = path.join(peer1SharedRoot, shareSlug);
	// Pre-create sync root so the backend has a writable destination.
	const readerDir = path.join(peer2SyncRoot, shareSlug);
	await mkdirForBoth(ownerDir);
	await mkdirForBoth(readerDir);

	await page.goto(peer1Web);
	await expect(page).toHaveTitle(APP_TITLE_PATTERN);
	await page.getByRole("button", { name: "Moje foldery" }).click();
	await waitForSharesReady(page);

	const shareName = `Compose Sync ${Date.now()}`;
	await createShareViaModal(page, shareName, ownerBackendPath(shareSlug));

	await openShareDetails(page, shareName);
	const folderIdCardText = await page
		.getByText("ID folderu")
		.locator("..")
		.innerText();
	const shareId = folderIdCardText.match(/[a-f0-9]{64}/)?.[0];
	if (!shareId) throw new Error("Failed to read Folder ID from details view");

	// Write the source file on the host side; the container sees it under /shared.
	const relativeFilePath = "nested/hello.txt";
	const ownerFilePath = path.join(ownerDir, relativeFilePath);
	const readerFilePath = path.join(readerDir, relativeFilePath);
	await mkdirForBoth(path.dirname(ownerFilePath));
	await fs.writeFile(ownerFilePath, "hello from compose peer one", "utf8");

	// Wait for the watcher to publish the file rather than guessing how long
	// ingestion takes in the container.
	await waitForPublishedPath(
		page,
		shareId,
		relativeFilePath,
		E2E_TIMEOUTS.composeSyncFile,
		peer1Web,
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
	await peer2.goto(peer2Web);
	await expect(peer2).toHaveTitle(APP_TITLE_PATTERN);
	await peer2.getByRole("button", { name: "Moje foldery" }).click();
	await waitForSharesReady(peer2);

	// The container syncs into /sync/<slug> which maps to peer-2-sync/<slug> on host.
	await joinShareViaModal(peer2, ticket, readerBackendPath(shareSlug));
	await waitForFile(readerFilePath, E2E_TIMEOUTS.composeSyncFile);
	await expect
		.poll(() => fs.readFile(readerFilePath, "utf8"), {
			timeout: E2E_TIMEOUTS.composeSyncFile,
		})
		.toBe("hello from compose peer one");
	await peer2.close();
});
