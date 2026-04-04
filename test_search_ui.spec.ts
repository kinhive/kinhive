import { type ChildProcess, spawn } from "node:child_process";
import fs from "node:fs/promises";
import { expect, test } from "@playwright/test";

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
		const res = await fetch(url);
		return res.ok;
	} catch {
		return false;
	}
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
		webPort: 3001,
		backendPort: 46816,
		irohDataDir: ".data/iroh-test-peer1",
	},
	{
		name: "peer2",
		webPort: 3002,
		backendPort: 46817,
		irohDataDir: ".data/iroh-test-peer2",
	},
];

let peerChildren: ChildProcess[] = [];

test.beforeAll(async () => {
	await fs.mkdir(".data", { recursive: true });

	// Ensure deterministic state per run.
	await Promise.all(
		peers.map((p) => fs.rm(p.irohDataDir, { recursive: true, force: true })),
	);

	try {
		for (const p of peers) {
			peerChildren.push(
				spawnDetached(
					"cargo",
					["run", "--manifest-path", "packages/backend/Cargo.toml"],
					".",
					{
						NODE_ENV: "test",
						BACKEND_STATS_PORT: String(p.backendPort),
						IROH_DATA_DIR: p.irohDataDir,
					},
				),
			);
			peerChildren.push(
				spawnDetached(
					"node",
					["--experimental-transform-types", "src/server.mts"],
					"packages/web",
					{
						NODE_ENV: "test",
						WEB_PORT: String(p.webPort),
						BACKEND_STATS_PORT: String(p.backendPort),
					},
				),
			);
		}

		// Wait for both peers to be ready via the web proxy -> backend.
		await waitFor(
			async () =>
				(await httpOk("http://localhost:3001/api/nodeInfo")) &&
				(await httpOk("http://localhost:3002/api/nodeInfo")),
			60_000,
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

test("create share and generate ticket", async ({ page }) => {
	await page.goto("/");
	await expect(page).toHaveTitle(/Kinhive/);

	const createInput = page.locator('input[placeholder="New share name..."]');
	await expect(createInput).toBeVisible();

	// Wait for initial shares load to complete (either empty state or an existing share)
	await page.waitForFunction(
		() => {
			const pageText = document.body.textContent || "";
			return pageText.includes("No shares yet") || pageText.includes("Details");
		},
		{ timeout: 10000 },
	);

	const shareName = `Test Share ${Date.now()}`;
	await createInput.fill(shareName);
	await page.getByRole("button", { name: "Create" }).click();

	await expect(page.locator(`text=${shareName}`)).toBeVisible();
	await page.getByRole("button", { name: "Details" }).first().click();

	await page.getByRole("button", { name: "Generate Read Ticket" }).click();
	const ticketTextarea = page.locator(
		'textarea[placeholder="Ticket will appear here..."]',
	);
	await expect(ticketTextarea).toBeVisible();
	await expect(ticketTextarea).not.toHaveValue("", { timeout: 30000 });
});

test("join via ticket between two peers", async ({ page, context }) => {
	test.setTimeout(60_000);
	await page.goto("/");
	await expect(page).toHaveTitle(/Kinhive/);

	// Wait for initial shares load to complete (either empty state or an existing share)
	await page.waitForFunction(
		() => {
			const pageText = document.body.textContent || "";
			return pageText.includes("No shares yet") || pageText.includes("Details");
		},
		{ timeout: 10000 },
	);

	const shareName = `Join Ticket Share ${Date.now()}`;
	await page.locator('input[placeholder="New share name..."]').fill(shareName);
	await page.getByRole("button", { name: "Create" }).click();
	await expect(page.getByRole("heading", { name: shareName })).toBeVisible();

	// Open details so we can capture the share id and generate a ticket.
	await page.getByRole("heading", { name: shareName }).click();

	const shareId = (
		await page
			.getByText("Share ID")
			.locator("..")
			.locator("div")
			.nth(1)
			.textContent()
	)?.trim();
	if (!shareId) throw new Error("Failed to read Share ID from details view");

	await page.getByRole("button", { name: "Generate Read Ticket" }).click();
	const ticketTextarea = page.locator(
		'textarea[placeholder="Ticket will appear here..."]',
	);
	await expect(ticketTextarea).toBeVisible();
	await expect(ticketTextarea).not.toHaveValue("", { timeout: 30000 });
	const ticket = await ticketTextarea.inputValue();

	// Join from a separate peer (second web server on a different port).
	const peer2 = await context.newPage();
	await peer2.goto("http://localhost:3002/");
	await expect(peer2).toHaveTitle(/Kinhive/);
	await peer2.waitForFunction(
		() => {
			const pageText = document.body.textContent || "";
			return pageText.includes("No shares yet") || pageText.includes("Details");
		},
		{ timeout: 10000 },
	);

	const joinRes = await peer2.request.post(
		"http://localhost:3002/api/shareJoin",
		{
			data: { ticket },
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
		const res = await peer2.request.get("http://localhost:3002/api/sharesList");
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
			timeout: 5_000,
			intervals: [250, 500, 1000],
		})
		.toBe("joined");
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
	await expect(page).toHaveTitle(/Kinhive/);
	await expect(page.getByText(/API Error:/)).toBeVisible();
	await expect(page.getByText(/forced shares list failure/)).toBeVisible();
});

test("opens and closes share details modal", async ({ page }) => {
	await page.goto("/");
	await expect(page).toHaveTitle(/Kinhive/);

	await page.waitForFunction(
		() => {
			const pageText = document.body.textContent || "";
			return pageText.includes("No shares yet") || pageText.includes("Details");
		},
		{ timeout: 10000 },
	);

	const shareName = `Modal Share ${Date.now()}`;
	await page.locator('input[placeholder="New share name..."]').fill(shareName);
	await page.getByRole("button", { name: "Create" }).click();
	await expect(page.getByRole("heading", { name: shareName })).toBeVisible();

	await page.getByRole("button", { name: "Details" }).first().click();
	await expect(page.getByText("Share ID")).toBeVisible();

	await page.locator("button", { hasText: "✕" }).first().click();
	await expect(page.getByText("Share ID")).not.toBeVisible();
});
