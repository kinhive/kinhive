import fs from "node:fs/promises";
import http, { type Server } from "node:http";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import {
	createWebServer,
	parseBackendStatsHost,
	parseWebHost,
} from "./server.mts";

let backendServer: Server | null = null;
let webServer: Server | null = null;
let backendBaseUrl = "";
let webBaseUrl = "";
let tempRoot = "";
let tempPublicDir = "";

async function startServer(server: Server): Promise<string> {
	await new Promise<void>((resolve) => {
		server.listen(0, "127.0.0.1", () => resolve());
	});
	const address = server.address();
	if (!address || typeof address === "string") {
		throw new Error("Server did not expose a TCP address");
	}
	return `http://127.0.0.1:${address.port}`;
}

async function stopServer(server: Server | null) {
	if (!server) return;
	await new Promise<void>((resolve, reject) => {
		server.close((err) => {
			if (err) reject(err);
			else resolve();
		});
	});
}

function rawRequest(
	rawPath: string,
): Promise<{ status: number; body: string }> {
	return new Promise((resolve, reject) => {
		const req = http.request(webBaseUrl, { path: rawPath }, (res) => {
			let body = "";
			res.setEncoding("utf8");
			res.on("data", (chunk) => {
				body += chunk;
			});
			res.on("end", () => resolve({ status: res.statusCode ?? 0, body }));
		});
		req.on("error", reject);
		req.end();
	});
}

beforeEach(async () => {
	tempRoot = await fs.mkdtemp(path.join(os.tmpdir(), "web-public-"));
	tempPublicDir = path.join(tempRoot, "pub");
	await fs.mkdir(tempPublicDir);
	await fs.writeFile(path.join(tempRoot, "secret.txt"), "SECRET");
	await fs.writeFile(
		path.join(tempPublicDir, "index.html"),
		"<html><body><h1>Test Index</h1></body></html>",
	);
	await fs.writeFile(path.join(tempPublicDir, "app.js"), "console.log('ok')");

	backendServer = http.createServer(async (req, res) => {
		if (req.url === "/api/echo-bytes" && req.method === "POST") {
			const chunks: Buffer[] = [];
			for await (const chunk of req) {
				chunks.push(Buffer.from(chunk));
			}
			const raw = Buffer.concat(chunks);
			res.writeHead(200, { "content-type": "application/octet-stream" });
			res.end(raw);
			return;
		}

		if (req.url === "/api/echo" && req.method === "POST") {
			const chunks: Buffer[] = [];
			for await (const chunk of req) {
				chunks.push(Buffer.from(chunk));
			}
			res.writeHead(200, { "content-type": "application/json" });
			res.end(
				JSON.stringify({
					method: req.method,
					headers: req.headers,
					body: Buffer.concat(chunks).toString("utf8"),
				}),
			);
			return;
		}

		if (req.url === "/api/upstream-error") {
			res.writeHead(500, { "content-type": "text/plain" });
			res.end("upstream failed");
			return;
		}

		if (req.url === "/api/midstream-abort") {
			res.writeHead(200, {
				"content-type": "application/json",
				"content-length": "1024",
			});
			res.write('{"partial":');
			setTimeout(() => {
				req.socket.destroy();
			}, 10);
			return;
		}

		res.writeHead(200, { "content-type": "application/json" });
		res.end(JSON.stringify({ ok: true, path: req.url }));
	});
	backendBaseUrl = await startServer(backendServer);

	webServer = createWebServer(backendBaseUrl, tempPublicDir);
	webBaseUrl = await startServer(webServer);
});

afterEach(async () => {
	await stopServer(webServer);
	await stopServer(backendServer);
	webServer = null;
	backendServer = null;
	if (tempRoot) {
		await fs.rm(tempRoot, { recursive: true, force: true });
	}
});

// Spec: specs/web-infrastructure.md § "Express Proxy Server"
describe("web server", () => {
	it("serves index at root", async () => {
		const res = await fetch(`${webBaseUrl}/`);
		const html = await res.text();

		expect(res.status).toBe(200);
		expect(html).toContain("Test Index");
	});

	it("serves static assets from public dir", async () => {
		const res = await fetch(`${webBaseUrl}/app.js`);
		const body = await res.text();

		expect(res.status).toBe(200);
		expect(res.headers.get("content-type")).toContain("application/javascript");
		expect(body).toContain("console.log");
	});

	// Spec: specs/deployment-security.md § "Delegated Auth Contract" [DELEGAUTH-001, DELEGAUTH-002]
	it("proxies API requests including body and method", async () => {
		const res = await fetch(`${webBaseUrl}/api/echo`, {
			method: "POST",
			headers: {
				"x-test-header": "hello",
				"x-forwarded-user": "spoofed",
				"content-type": "application/json",
			},
			body: JSON.stringify({ a: 1 }),
		});
		const payload = (await res.json()) as {
			method: string;
			headers: Record<string, string | undefined>;
			body: string;
		};

		expect(res.status).toBe(200);
		expect(payload.method).toBe("POST");
		expect(payload.headers["x-test-header"]).toBe("hello");
		// Identity headers reach the backend verbatim, so the perimeter proxy —
		// not the app — owns stripping them.
		expect(payload.headers["x-forwarded-user"]).toBe("spoofed");
		expect(payload.body).toBe(JSON.stringify({ a: 1 }));
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-002)
	it("passes through upstream status and body", async () => {
		const res = await fetch(`${webBaseUrl}/api/upstream-error`);
		const text = await res.text();

		expect(res.status).toBe(500);
		expect(text).toContain("upstream failed");
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-003)
	it("preserves arbitrary non-UTF-8 bytes in proxied request bodies", async () => {
		const rawBytes = new Uint8Array([0xff, 0xfe, 0x80, 0x00, 0x41, 0xc3]);
		const res = await fetch(`${webBaseUrl}/api/echo-bytes`, {
			method: "POST",
			headers: { "content-type": "application/octet-stream" },
			body: rawBytes,
		});
		const echoed = new Uint8Array(await res.arrayBuffer());

		expect(res.status).toBe(200);
		expect(Array.from(echoed)).toEqual(Array.from(rawBytes));
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-003)
	it("rejects oversized /api request bodies with 413 Payload Too Large", async () => {
		const oversized = new Uint8Array(2 * 1024 * 1024 + 16);
		const res = await fetch(`${webBaseUrl}/api/echo`, {
			method: "POST",
			headers: { "content-type": "application/octet-stream" },
			body: oversized,
		});
		const payload = (await res.json()) as { error?: string };

		expect(res.status).toBe(413);
		expect(payload.error).toBe("payload too large");
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-004)
	it("returns generic 502 JSON without leaking upstream host/port when backend is unreachable", async () => {
		const deadProxy = createWebServer("http://127.0.0.1:1", tempPublicDir);
		const deadUrl = await startServer(deadProxy);
		try {
			const res = await fetch(`${deadUrl}/api/nodeInfo`);
			const text = await res.text();

			expect(res.status).toBe(502);
			expect(res.headers.get("content-type")).toContain("application/json");
			expect(text).not.toContain("127.0.0.1");
			expect(text).not.toContain("ECONNREFUSED");
			expect(JSON.parse(text)).toEqual({ error: "bad gateway" });
		} finally {
			await stopServer(deadProxy);
		}
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-004)
	it("destroys downstream response without unhandledRejection when upstream aborts mid-stream", async () => {
		const rejections: unknown[] = [];
		const onRejection = (reason: unknown) => {
			rejections.push(reason);
		};
		process.on("unhandledRejection", onRejection);

		try {
			const res = await fetch(`${webBaseUrl}/api/midstream-abort`);
			await expect(res.text()).rejects.toThrow();
			await new Promise((resolve) => setTimeout(resolve, 50));

			expect(rejections).toEqual([]);
		} finally {
			process.off("unhandledRejection", onRejection);
		}
	});

	// Spec: specs/web-infrastructure.md § "Trust Boundary TB-WEB-PATH" (WEBPATH-001)
	it("returns 404 for unknown routes", async () => {
		const res = await fetch(`${webBaseUrl}/missing.txt`);
		const text = await res.text();

		expect(res.status).toBe(404);
		expect(text).toContain("Not found");
	});

	it("ignores query strings and fragments when resolving static files", async () => {
		const res = await fetch(`${webBaseUrl}/app.js?v=1#top`);
		const body = await res.text();

		expect(res.status).toBe(200);
		expect(body).toContain("console.log");
	});

	const traversalPayloads = [
		"/../secret.txt",
		"/%2e%2e/secret.txt",
		"/%2e%2e%2fsecret.txt",
		"/%2E%2E/%2E%2E/secret.txt",
		"/sub/..%2f..%2fsecret.txt",
		"/deep/../../secret.txt",
		"/..%5csecret.txt",
		"/%252e%252e%252fsecret.txt",
	];

	it.each(traversalPayloads)(
		"rejects path traversal payload %s",
		async (rawPath) => {
			const res = await rawRequest(rawPath);

			expect(res.status).toBe(404);
			expect(res.body).not.toContain("SECRET");
		},
	);

	// Spec: specs/web-infrastructure.md § "Trust Boundary TB-WEB-PATH" (WEBPATH-001)
	it("rejects malformed and NUL percent encodings", async () => {
		for (const rawPath of ["/%zz", "/%00secret", "/app%00.js"]) {
			const res = await rawRequest(rawPath);

			expect(res.status).toBe(404);
			expect(res.body).not.toContain("SECRET");
		}
	});

	// Spec: specs/web-infrastructure.md § "Trust Boundary TB-WEB-PATH" (WEBPATH-001)
	it("does not follow symlinks out of the public dir", async () => {
		await fs.symlink(
			path.join(tempRoot, "secret.txt"),
			path.join(tempPublicDir, "linked.txt"),
		);

		const res = await rawRequest("/linked.txt");

		expect(res.status).toBe(404);
		expect(res.body).not.toContain("SECRET");
	});

	// Spec: specs/web-infrastructure.md § "Trust Boundary TB-WEB-PATH" (WEBPATH-001)
	it("resolves dot segments that stay inside the public dir", async () => {
		const res = await rawRequest("/sub/../app.js");

		expect(res.status).toBe(200);
		expect(res.body).toContain("console.log");
	});
});

// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-001)
describe("parseBackendStatsHost", () => {
	it("passes a single host through unchanged", () => {
		expect(parseBackendStatsHost("127.0.0.1")).toBe("127.0.0.1");
		expect(parseBackendStatsHost("backend.internal")).toBe("backend.internal");
	});

	it("uses the first entry of a comma-separated bind list", () => {
		expect(parseBackendStatsHost("127.0.0.1,::1")).toBe("127.0.0.1");
		expect(parseBackendStatsHost("  ::1 , 127.0.0.1 ")).toBe("[::1]");
	});

	it("brackets an IPv6 literal so the URL is well-formed", () => {
		expect(parseBackendStatsHost("::1")).toBe("[::1]");
		expect(parseBackendStatsHost("[::1]")).toBe("[::1]");
	});

	it("falls back to localhost when the value is empty or unset", () => {
		expect(parseBackendStatsHost(undefined)).toBe("localhost");
		expect(parseBackendStatsHost("")).toBe("localhost");
		expect(parseBackendStatsHost("  ,  ")).toBe("localhost");
	});

	it("rejects entries that cannot be a host", () => {
		expect(() => parseBackendStatsHost("http://backend")).toThrow(
			/not a valid host name/,
		);
		expect(() => parseBackendStatsHost("backend/path")).toThrow(
			/not a valid host name/,
		);
		expect(() => parseBackendStatsHost("us*er@host")).toThrow(
			/not a valid host name/,
		);
	});
});

// Spec: specs/web-infrastructure.md § "Bind Address" (WEBHOST-001)
describe("parseWebHost", () => {
	it("defaults to loopback when WEB_HOST is unset", () => {
		expect(parseWebHost(undefined)).toBe("127.0.0.1");
	});

	it("treats a set-but-empty value as an all-interfaces opt-in", () => {
		expect(parseWebHost("")).toBeUndefined();
		expect(parseWebHost("   ")).toBeUndefined();
	});

	it("passes explicit addresses through", () => {
		expect(parseWebHost("127.0.0.1")).toBe("127.0.0.1");
		expect(parseWebHost("0.0.0.0")).toBe("0.0.0.0");
		expect(parseWebHost("localhost")).toBe("localhost");
	});

	it("unbrackets IPv6 literals for the listen call", () => {
		expect(parseWebHost("::1")).toBe("::1");
		expect(parseWebHost("[::1]")).toBe("::1");
	});

	it("rejects values that cannot be a host", () => {
		expect(() => parseWebHost("http://web")).toThrow(/not a valid host name/);
		expect(() => parseWebHost("web/path")).toThrow(/not a valid host name/);
		expect(() => parseWebHost("us*er@host")).toThrow(/not a valid host name/);
	});
});

// Spec: specs/web-infrastructure.md § "Bind Address" (WEBHOST-001)
describe("web server bind default", () => {
	it("binds loopback when the WEB_HOST default is used", async () => {
		const server = createWebServer("http://127.0.0.1:1", tempPublicDir);
		await new Promise<void>((resolve) => {
			server.listen(0, parseWebHost(undefined), () => resolve());
		});

		try {
			const address = server.address();
			expect(
				address && typeof address !== "string" ? address.address : null,
			).toBe("127.0.0.1");
		} finally {
			await stopServer(server);
		}
	});
});
