/// <reference types="node" />
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { expect, test } from "@playwright/test";
import {
	createShareViaModal,
	joinShareViaModal,
	openShareDetails,
	waitForSharesReady,
} from "./test_search_ui.helpers";

const peer1Web = process.env.COMPOSE_PEER1_URL ?? "http://peer-1-web:3000";
const peer2Web = process.env.COMPOSE_PEER2_URL ?? "http://peer-2-web:3002";

const execFileAsync = promisify(execFile);

async function sleep(ms: number) {
	await new Promise((r) => setTimeout(r, ms));
}

async function runInBackendContainer(container: string, shellCommand: string) {
	const { stdout } = await execFileAsync("docker", [
		"exec",
		container,
		"/bin/busybox",
		"sh",
		"-c",
		shellCommand,
	]);
	return stdout;
}

async function waitForSyncedFile(
	container: string,
	filePath: string,
	expectedText: string,
	timeoutMs: number,
) {
	const deadline = Date.now() + timeoutMs;
	while (Date.now() < deadline) {
		try {
			const content = await runInBackendContainer(
				container,
				`/bin/busybox cat ${JSON.stringify(filePath)}`,
			);
			if (content.trim() === expectedText) {
				return;
			}
		} catch {
			// File not present yet; continue polling.
		}
		await sleep(500);
	}
	throw new Error(`Timed out waiting for synced file ${filePath}`);
}

test.beforeAll(async () => {
	await runInBackendContainer(
		"kinhive-peer-1-backend",
		"/bin/busybox rm -rf /shared/* && /bin/busybox mkdir -p /shared",
	);
	await runInBackendContainer(
		"kinhive-peer-2-backend",
		"/bin/busybox rm -rf /sync/* && /bin/busybox mkdir -p /sync",
	);
});

test("compose: create share and generate ticket", async ({ page }) => {
	await page.goto(peer1Web);
	await expect(page).toHaveTitle(/Kinhive/);
	await page.getByRole("button", { name: "Shares" }).click();
	await waitForSharesReady(page);

	const shareSlug = `compose-ticket-${Date.now()}`;
	await runInBackendContainer(
		"kinhive-peer-1-backend",
		`/bin/busybox mkdir -p /shared/${shareSlug}`,
	);

	await createShareViaModal(
		page,
		`Compose Ticket ${Date.now()}`,
		`/shared/${shareSlug}`,
	);
	await openShareDetails(page);

	await page.getByRole("button", { name: "Generate Read Ticket" }).click();
	const ticketTextarea = page.locator(
		'textarea[placeholder="Ticket will appear here..."]',
	);
	await expect(ticketTextarea).toBeVisible();
	await expect(ticketTextarea).not.toHaveValue("", { timeout: 30000 });
});

test("compose: syncs a file from peer one into peer two", async ({
	page,
	context,
}) => {
	test.setTimeout(120_000);

	const shareSlug = `compose-sync-${Date.now()}`;
	await runInBackendContainer(
		"kinhive-peer-1-backend",
		`/bin/busybox mkdir -p /shared/${shareSlug}`,
	);
	await runInBackendContainer(
		"kinhive-peer-2-backend",
		`/bin/busybox mkdir -p /sync/${shareSlug}`,
	);

	await page.goto(peer1Web);
	await expect(page).toHaveTitle(/Kinhive/);
	await page.getByRole("button", { name: "Shares" }).click();
	await waitForSharesReady(page);

	const shareName = `Compose Sync ${Date.now()}`;
	await createShareViaModal(page, shareName, `/shared/${shareSlug}`);

	const relativeFilePath = "nested/hello.txt";
	const ownerFilePath = `/shared/${shareSlug}/${relativeFilePath}`;
	const readerFilePath = `/sync/${shareSlug}/${relativeFilePath}`;
	await runInBackendContainer(
		"kinhive-peer-1-backend",
		`/bin/busybox mkdir -p /shared/${shareSlug}/nested && /bin/busybox sh -c 'printf %s ${JSON.stringify("hello from compose peer one")} > ${JSON.stringify(ownerFilePath)}'`,
	);

	// Backend watcher polls for file changes; allow one polling cycle.
	await sleep(3_500);

	await openShareDetails(page, shareName);
	await page.getByRole("button", { name: "Generate Read Ticket" }).click();
	const ticketTextarea = page.locator(
		'textarea[placeholder="Ticket will appear here..."]',
	);
	await expect(ticketTextarea).not.toHaveValue("", { timeout: 30_000 });
	const ticket = await ticketTextarea.inputValue();

	const peer2 = await context.newPage();
	await peer2.goto(peer2Web);
	await expect(peer2).toHaveTitle(/Kinhive/);
	await peer2.getByRole("button", { name: "Shares" }).click();
	await waitForSharesReady(peer2);

	await joinShareViaModal(peer2, ticket, `/sync/${shareSlug}`);
	await waitForSyncedFile(
		"kinhive-peer-2-backend",
		readerFilePath,
		"hello from compose peer one",
		45_000,
	);
	await peer2.close();
});
