import fsSync from "node:fs";
import fs from "node:fs/promises";
import http, { type Server } from "node:http";
import os from "node:os";
import path from "node:path";
import { PassThrough, Readable } from "node:stream";
import zlib from "node:zlib";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
	createWebServer,
	getRequestBody,
	parseBackendStatsHost,
	parseWebHost,
	PayloadTooLargeError,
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
		server.closeAllConnections?.();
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
	it("rejects symlinked index.html pointing outside the public dir with 404 on / and /index.html", async () => {
		const indexPath = path.join(tempPublicDir, "index.html");
		await fs.unlink(indexPath);

		const fallbackRes = await fetch(`${webBaseUrl}/`);
		expect(fallbackRes.status).toBe(200);
		expect(await fallbackRes.text()).toContain(
			"Web Stats (build client first)",
		);

		await fs.symlink(path.join(tempRoot, "secret.txt"), indexPath);

		for (const route of ["/", "/index.html", "/?v=1"]) {
			const res = await fetch(`${webBaseUrl}${route}`);
			const body = await res.text();
			expect(res.status).toBe(404);
			expect(body).not.toContain("SECRET");
		}

		await fs.unlink(indexPath);
		await fs.symlink(path.join(tempRoot, "missing.html"), indexPath);

		for (const route of ["/", "/index.html"]) {
			const res = await fetch(`${webBaseUrl}${route}`);
			await res.body?.cancel();
			expect(res.status).toBe(404);
		}
	});

	// Spec: specs/web-infrastructure.md § "Trust Boundary TB-WEB-PATH" (WEBPATH-001)
	it("resolves dot segments that stay inside the public dir", async () => {
		const res = await rawRequest("/sub/../app.js");

		expect(res.status).toBe(200);
		expect(res.body).toContain("console.log");
	});

	// Spec: specs/web-infrastructure.md § "Trust Boundary TB-WEB-PATH" (WEBPATH-001)
	it("returns 404 for directories inside the public dir without SPA fallback", async () => {
		await fs.mkdir(path.join(tempPublicDir, "assets"));

		const res = await fetch(`${webBaseUrl}/assets`);
		const text = await res.text();

		expect(res.status).toBe(404);
		expect(text).toBe("Not found");
	});

	// Spec: specs/web-infrastructure.md § "Static Assets"
	it("serves fallback HTML when index.html is missing and 500 on non-ENOENT read error", async () => {
		await fs.unlink(path.join(tempPublicDir, "index.html"));
		const fallbackRes = await fetch(`${webBaseUrl}/`);
		expect(fallbackRes.status).toBe(200);
		expect(await fallbackRes.text()).toContain(
			"Web Stats (build client first)",
		);

		await fs.mkdir(path.join(tempPublicDir, "index.html"));
		const errRes = await fetch(`${webBaseUrl}/`);
		await errRes.body?.cancel();
		expect(errRes.status).toBe(500);
	});

	// Spec: specs/web-infrastructure.md § "Static Assets"
	it("handles statSync ENOENT as 404 and EACCES as 500 without unhandledRejection", async () => {
		const rejections: unknown[] = [];
		const onRejection = (reason: unknown) => rejections.push(reason);
		process.on("unhandledRejection", onRejection);

		try {
			const statSpy = vi.spyOn(fsSync, "statSync");
			statSpy.mockImplementationOnce(() => {
				throw Object.assign(new Error("missing"), { code: "ENOENT" });
			});
			const res404 = await fetch(`${webBaseUrl}/app.js`);
			await res404.body?.cancel();
			expect(res404.status).toBe(404);

			statSpy.mockImplementationOnce(() => {
				throw Object.assign(new Error("denied"), { code: "EACCES" });
			});
			const res500 = await fetch(`${webBaseUrl}/app.js`);
			await res500.body?.cancel();
			expect(res500.status).toBe(500);
			expect(rejections).toEqual([]);
		} finally {
			process.off("unhandledRejection", onRejection);
		}
	});

	// Spec: specs/web-infrastructure.md § "Static Assets"
	it("handles createReadStream pre-open EACCES and ENOENT errors without crashing", async () => {
		const rejections: unknown[] = [];
		const onRejection = (reason: unknown) => rejections.push(reason);
		process.on("unhandledRejection", onRejection);

		try {
			if (process.getuid?.() !== 0) {
				const secretAsset = path.join(tempPublicDir, "locked.txt");
				await fs.writeFile(secretAsset, "locked");
				await fs.chmod(secretAsset, 0o000);
				try {
					const realRes = await fetch(`${webBaseUrl}/locked.txt`);
					await realRes.body?.cancel();
					expect(realRes.status).toBe(500);
				} finally {
					await fs.chmod(secretAsset, 0o644);
				}
			}

			const streamSpy = vi.spyOn(fsSync, "createReadStream");
			streamSpy.mockImplementationOnce(() => {
				const fake = new PassThrough();
				queueMicrotask(() => {
					fake.emit(
						"error",
						Object.assign(new Error("vanished"), { code: "ENOENT" }),
					);
				});
				return fake as unknown as fsSync.ReadStream;
			});

			const enoentRes = await fetch(`${webBaseUrl}/app.js`);
			await enoentRes.body?.cancel();
			expect(enoentRes.status).toBe(404);
			expect(rejections).toEqual([]);
		} finally {
			process.off("unhandledRejection", onRejection);
		}
	});

	// Spec: specs/web-infrastructure.md § "Static Assets"
	it("destroys response cleanly on mid-stream createReadStream error and keeps server healthy", async () => {
		const rejections: unknown[] = [];
		const onRejection = (reason: unknown) => rejections.push(reason);
		process.on("unhandledRejection", onRejection);

		try {
			vi.spyOn(fsSync, "createReadStream").mockImplementationOnce(() => {
				const fake = new PassThrough();
				queueMicrotask(() => {
					fake.emit("open");
					fake.write("partial-content");
					setTimeout(() => {
						fake.emit(
							"error",
							Object.assign(new Error("io error"), { code: "EIO" }),
						);
					}, 10);
				});
				return fake as unknown as fsSync.ReadStream;
			});

			const res = await fetch(`${webBaseUrl}/app.js`);
			expect(res.status).toBe(200);
			await expect(res.text()).rejects.toThrow();

			const followUp = await fetch(`${webBaseUrl}/app.js`);
			expect(followUp.status).toBe(200);
			expect(await followUp.text()).toContain("console.log");
			expect(rejections).toEqual([]);
		} finally {
			process.off("unhandledRejection", onRejection);
		}
	});

	// Spec: specs/web-infrastructure.md § "Static Assets"
	it("destroys static ReadStream when downstream client disconnects early", async () => {
		let capturedStream: Readable | null = null;
		vi.spyOn(fsSync, "createReadStream").mockImplementationOnce(() => {
			const fake = new Readable({
				read() {},
			});
			capturedStream = fake;
			queueMicrotask(() => {
				fake.emit("open");
				fake.push("first-chunk");
			});
			return fake as unknown as fsSync.ReadStream;
		});

		await new Promise<void>((resolve, reject) => {
			const req = http.request(`${webBaseUrl}/app.js`, (res) => {
				res.once("data", () => {
					req.destroy();
					res.destroy();
					resolve();
				});
			});
			req.on("error", reject);
			req.end();
		});

		await vi.waitFor(() => {
			expect(capturedStream?.destroyed).toBe(true);
		});
	});

	const mimeCases: Array<[string, string]> = [
		["page.html", "text/html"],
		["script.js", "application/javascript"],
		["module.mjs", "application/javascript"],
		["styles.css", "text/css"],
		["manifest.json", "application/json"],
		["data.JSON", "application/json"],
		["icon.svg", "image/svg+xml"],
		["logo.png", "image/png"],
		["engine.wasm", "application/wasm"],
		["favicon.ico", "image/x-icon"],
		["notes.txt", "text/plain"],
		["archive.bin", "text/plain"],
	];

	// Spec: specs/web-infrastructure.md § "Static Assets"
	it.each(mimeCases)(
		"serves %s with Content-Type %s",
		async (filename, expectedType) => {
			await fs.writeFile(path.join(tempPublicDir, filename), "content");
			const res = await fetch(`${webBaseUrl}/${filename}`);
			expect(res.status).toBe(200);
			expect(res.headers.get("content-type")).toBe(expectedType);
			await res.arrayBuffer();
		},
	);

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-002)
	it("strips hop-by-hop and Connection-listed headers in both directions while keeping DELEGAUTH headers", async () => {
		const customBackend = http.createServer(async (req, res) => {
			const chunks: Buffer[] = [];
			for await (const chunk of req) {
				chunks.push(Buffer.from(chunk));
			}
			res.writeHead(200, {
				"content-type": "application/json",
				connection: "keep-alive, x-res-hop",
				"keep-alive": "timeout=99",
				"x-res-hop": "secret-hop",
				trailers: "X-Done",
				"x-end-to-end": "visible",
			});
			res.end(JSON.stringify({ receivedHeaders: req.headers }));
		});
		const customBackendUrl = await startServer(customBackend);
		const customWeb = createWebServer(customBackendUrl, tempPublicDir);
		const customWebUrl = await startServer(customWeb);

		try {
			const response = await new Promise<{
				status: number;
				headers: http.IncomingHttpHeaders;
				body: string;
			}>((resolve, reject) => {
				const req = http.request(
					`${customWebUrl}/api/echo`,
					{
						method: "POST",
						agent: false,
						headers: {
							connection: "x-req-hop, close",
							"x-req-hop": "drop-me",
							"proxy-authorization": "Basic secret",
							trailers: "X-Check",
							"x-forwarded-user": "alice",
							authorization: "Bearer token-123",
							"content-type": "application/json",
						},
					},
					(res) => {
						let body = "";
						res.setEncoding("utf8");
						res.on("data", (chunk) => {
							body += chunk;
						});
						res.on("end", () => {
							resolve({
								status: res.statusCode ?? 0,
								headers: res.headers,
								body,
							});
						});
					},
				);
				req.on("error", reject);
				req.end("{}");
			});

			expect(response.status).toBe(200);
			const parsed = JSON.parse(response.body) as {
				receivedHeaders: Record<string, string | undefined>;
			};
			expect(parsed.receivedHeaders["x-forwarded-user"]).toBe("alice");
			expect(parsed.receivedHeaders["authorization"]).toBe("Bearer token-123");
			expect(parsed.receivedHeaders["x-req-hop"]).toBeUndefined();
			expect(parsed.receivedHeaders["proxy-authorization"]).toBeUndefined();
			expect(parsed.receivedHeaders["trailers"]).toBeUndefined();

			expect(response.headers["x-end-to-end"]).toBe("visible");
			expect(response.headers["x-res-hop"]).toBeUndefined();
			expect(response.headers["keep-alive"]).toBeUndefined();
			expect(response.headers["trailers"]).toBeUndefined();
		} finally {
			await stopServer(customWeb);
			await stopServer(customBackend);
		}
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-002)
	it("strips content-encoding and compressed content-length on gzipped responses while preserving uncompressed content-length", async () => {
		const payloadJson = JSON.stringify({ compressed: true, count: 42 });
		const gzipped = zlib.gzipSync(Buffer.from(payloadJson, "utf8"));
		const plain = Buffer.from(JSON.stringify({ plain: true }), "utf8");

		const customBackend = http.createServer((req, res) => {
			if (req.url === "/api/gzip") {
				res.writeHead(200, {
					"content-type": "application/json",
					"content-encoding": "gzip",
					"content-length": String(gzipped.length),
				});
				res.end(gzipped);
				return;
			}
			res.writeHead(200, {
				"content-type": "application/json",
				"content-length": String(plain.length),
			});
			res.end(plain);
		});
		const customBackendUrl = await startServer(customBackend);
		const customWeb = createWebServer(customBackendUrl, tempPublicDir);
		const customWebUrl = await startServer(customWeb);

		try {
			const gzRes = await fetch(`${customWebUrl}/api/gzip`);
			expect(gzRes.status).toBe(200);
			expect(gzRes.headers.get("content-encoding")).toBeNull();
			expect(gzRes.headers.get("content-length")).toBeNull();
			expect(await gzRes.json()).toEqual({ compressed: true, count: 42 });

			const plainRes = await fetch(`${customWebUrl}/api/plain`);
			expect(plainRes.status).toBe(200);
			expect(plainRes.headers.get("content-length")).toBe(String(plain.length));
			expect(await plainRes.json()).toEqual({ plain: true });
		} finally {
			await stopServer(customWeb);
			await stopServer(customBackend);
		}
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-002)
	it("preserves multiple Set-Cookie headers and does not follow upstream redirects", async () => {
		const customBackend = http.createServer((req, res) => {
			if (req.url === "/api/cookies") {
				res.setHeader("Set-Cookie", [
					"a=1; Path=/",
					"b=2; Expires=Wed, 21 Oct 2015 07:28:00 GMT; HttpOnly",
				]);
				res.writeHead(200, { "content-type": "application/json" });
				res.end(JSON.stringify({ ok: true }));
				return;
			}
			if (req.url === "/api/redirect") {
				res.writeHead(302, { location: "/api/target" });
				res.end();
				return;
			}
			res.writeHead(200);
			res.end("target");
		});
		const customBackendUrl = await startServer(customBackend);
		const customWeb = createWebServer(customBackendUrl, tempPublicDir);
		const customWebUrl = await startServer(customWeb);

		try {
			const cookieRes = await fetch(`${customWebUrl}/api/cookies`);
			await cookieRes.body?.cancel();
			expect(cookieRes.status).toBe(200);
			expect(cookieRes.headers.getSetCookie()).toEqual([
				"a=1; Path=/",
				"b=2; Expires=Wed, 21 Oct 2015 07:28:00 GMT; HttpOnly",
			]);

			const redirRes = await fetch(`${customWebUrl}/api/redirect`, {
				redirect: "manual",
			});
			await redirRes.body?.cancel();
			expect(redirRes.status).toBe(302);
			expect(redirRes.headers.get("location")).toBe("/api/target");
		} finally {
			await stopServer(customWeb);
			await stopServer(customBackend);
		}
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-004)
	it("propagates client disconnect abort to upstream fetch without aborting normal slow POSTs", async () => {
		let backendSawAbort = false;
		let resolveHangArrived!: () => void;
		const hangArrived = new Promise<void>((resolve) => {
			resolveHangArrived = resolve;
		});
		const slowBackend = http.createServer(async (req, res) => {
			if (req.url === "/api/slow-post" && req.method === "POST") {
				const chunks: Buffer[] = [];
				for await (const chunk of req) {
					chunks.push(Buffer.from(chunk));
				}
				await new Promise((resolve) => setTimeout(resolve, 40));
				res.writeHead(200, { "content-type": "application/json" });
				res.end(
					JSON.stringify({ body: Buffer.concat(chunks).toString("utf8") }),
				);
				return;
			}

			// Hang until client/proxy aborts
			const markAborted = () => {
				if (!res.writableFinished) {
					backendSawAbort = true;
				}
			};
			res.on("close", markAborted);
			if (res.destroyed || res.closed) {
				markAborted();
			}
			try {
				for await (const _chunk of req) {
					// consume body if POST
				}
			} catch {
				markAborted();
			} finally {
				resolveHangArrived();
			}
		});
		const slowBackendUrl = await startServer(slowBackend);
		const customWeb = createWebServer(slowBackendUrl, tempPublicDir, {
			proxyTimeoutMs: 5000,
		});
		const customWebUrl = await startServer(customWeb);

		try {
			// Normal POST completes even though req emits 'close' right after body arrives
			const postRes = await fetch(`${customWebUrl}/api/slow-post`, {
				method: "POST",
				body: "hello-post",
			});
			expect(postRes.status).toBe(200);
			expect(await postRes.json()).toEqual({ body: "hello-post" });

			// Client disconnect aborts pending upstream fetch
			const ac = new AbortController();
			const hangFetch = fetch(`${customWebUrl}/api/hang`, {
				method: "POST",
				body: "payload",
				signal: ac.signal,
			});
			await hangArrived;
			ac.abort();
			await expect(hangFetch).rejects.toThrow();

			await vi.waitFor(() => {
				expect(backendSawAbort).toBe(true);
			});
		} finally {
			customWeb.closeAllConnections();
			slowBackend.closeAllConnections();
			await stopServer(customWeb);
			await stopServer(slowBackend);
		}
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-004)
	it(
		"returns 502 on upstream timeout before headers and destroys response on mid-stream timeout",
		{ timeout: 30000 },
		async () => {
			const rejections: unknown[] = [];
			const onRejection = (reason: unknown) => rejections.push(reason);
			process.on("unhandledRejection", onRejection);

			const hungBackend = http.createServer((req, res) => {
				if (req.url === "/api/midstream-stall") {
					res.writeHead(200, { "content-type": "application/octet-stream" });
					res.write("first-bytes");
					return;
				}
				// Never respond for /api/hang-headers
			});
			const hungBackendUrl = await startServer(hungBackend);
			let headersReceived: () => void;
			const headersReceivedPromise = new Promise<void>((resolve) => {
				headersReceived = resolve;
			});

			const timedWeb = createWebServer(hungBackendUrl, tempPublicDir, {
				proxyTimeoutMs: 300,
				onUpstreamHeaders: () => {
					if (headersReceived) headersReceived();
				},
			});
			const timedWebUrl = await startServer(timedWeb);

			try {
				const backendStarted = new Promise<void>((resolve) => {
					hungBackend.on("request", (req) => {
						if (req.url === "/api/hang-headers") resolve();
					});
				});

				const headerTimeoutResPromise = fetch(
					`${timedWebUrl}/api/hang-headers`,
				);
				await backendStarted;
				await Promise.race([
					headersReceivedPromise,
					new Promise((resolve) => setTimeout(resolve, 500)),
				]);

				const headerTimeoutRes = await headerTimeoutResPromise;
				expect(headerTimeoutRes.status).toBe(502);
				expect(await headerTimeoutRes.json()).toEqual({ error: "bad gateway" });

				const midRes = await fetch(`${timedWebUrl}/api/midstream-stall`);
				expect(midRes.status).toBe(200);
				await expect(midRes.text()).rejects.toThrow();

				await new Promise((resolve) => setTimeout(resolve, 100));
				expect(rejections).toEqual([]);
			} finally {
				process.off("unhandledRejection", onRejection);
				timedWeb.closeAllConnections();
				hungBackend.closeAllConnections();
				await stopServer(timedWeb);
				await stopServer(hungBackend);
			}
		},
	);

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-003)
	it("settles cleanly when client aborts mid-body on /api POST without unhandledRejection", async () => {
		const rejections: unknown[] = [];
		const onRejection = (reason: unknown) => rejections.push(reason);
		process.on("unhandledRejection", onRejection);

		try {
			await new Promise<void>((resolve) => {
				const req = http.request(`${webBaseUrl}/api/echo`, {
					method: "POST",
					headers: {
						"content-length": "1024",
						"content-type": "application/octet-stream",
					},
				});
				req.on("error", () => resolve());
				req.on("close", () => resolve());
				req.write("partial", () => {
					setImmediate(() => {
						req.destroy();
					});
				});
			});

			await new Promise((resolve) => setTimeout(resolve, 100));
			expect(rejections).toEqual([]);

			const followUp = await fetch(`${webBaseUrl}/api/echo`, {
				method: "POST",
				body: "ok",
			});
			await followUp.body?.cancel();
			expect(followUp.status).toBe(200);
		} finally {
			process.off("unhandledRejection", onRejection);
		}
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-003)
	it("strips Expect: 100-continue before forwarding buffered POST bodies upstream", async () => {
		const payload = "x".repeat(2048);
		const response = await new Promise<{
			status: number;
			body: string;
		}>((resolve, reject) => {
			let bodySent = false;
			let fallbackTimer: ReturnType<typeof setTimeout> | undefined;
			const req = http.request(
				`${webBaseUrl}/api/echo`,
				{
					method: "POST",
					agent: false,
					headers: {
						expect: "100-continue",
						"content-length": String(Buffer.byteLength(payload)),
						"content-type": "application/octet-stream",
					},
				},
				(res) => {
					let body = "";
					res.setEncoding("utf8");
					res.on("data", (chunk) => {
						body += chunk;
					});
					res.on("end", () => {
						resolve({ status: res.statusCode ?? 0, body });
					});
				},
			);
			const sendBody = () => {
				if (bodySent) return;
				bodySent = true;
				if (fallbackTimer !== undefined) {
					clearTimeout(fallbackTimer);
					fallbackTimer = undefined;
				}
				req.end(payload);
			};
			req.on("continue", sendBody);
			fallbackTimer = setTimeout(sendBody, 500);
			req.on("close", () => {
				if (fallbackTimer !== undefined) {
					clearTimeout(fallbackTimer);
					fallbackTimer = undefined;
				}
			});
			req.on("error", reject);
		});

		expect(response.status).toBe(200);
		const parsed = JSON.parse(response.body) as {
			headers: Record<string, string | undefined>;
			body: string;
		};
		expect(parsed.body).toBe(payload);
		expect(parsed.headers.expect).toBeUndefined();
	});

	// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-002)
	it("decompresses deflate and brotli responses and preserves HEAD compressed metadata without a body", async () => {
		const jsonBody = Buffer.from(JSON.stringify({ codec: "ok" }), "utf8");
		const deflated = zlib.deflateSync(jsonBody);
		const brotli = zlib.brotliCompressSync(jsonBody);
		const gzipped = zlib.gzipSync(jsonBody);

		const customBackend = http.createServer((req, res) => {
			if (req.url === "/api/deflate") {
				res.writeHead(200, {
					"content-type": "application/json",
					"content-encoding": "deflate",
					"content-length": String(deflated.length),
				});
				res.end(deflated);
				return;
			}
			if (req.url === "/api/br") {
				res.writeHead(200, {
					"content-type": "application/json",
					"content-encoding": "br",
					"content-length": String(brotli.length),
				});
				res.end(brotli);
				return;
			}
			if (req.url === "/api/head-gzip" && req.method === "HEAD") {
				res.writeHead(200, {
					"content-type": "application/json",
					"content-encoding": "gzip",
					"content-length": String(gzipped.length),
				});
				res.end();
				return;
			}
			res.writeHead(404);
			res.end();
		});
		const customBackendUrl = await startServer(customBackend);
		const customWeb = createWebServer(customBackendUrl, tempPublicDir);
		const customWebUrl = await startServer(customWeb);

		try {
			const deflateRes = await fetch(`${customWebUrl}/api/deflate`);
			expect(deflateRes.status).toBe(200);
			expect(deflateRes.headers.get("content-encoding")).toBeNull();
			expect(deflateRes.headers.get("content-length")).toBeNull();
			expect(await deflateRes.json()).toEqual({ codec: "ok" });

			const brRes = await fetch(`${customWebUrl}/api/br`);
			expect(brRes.status).toBe(200);
			expect(brRes.headers.get("content-encoding")).toBeNull();
			expect(brRes.headers.get("content-length")).toBeNull();
			expect(await brRes.json()).toEqual({ codec: "ok" });

			const headRes = await fetch(`${customWebUrl}/api/head-gzip`, {
				method: "HEAD",
			});
			expect(headRes.status).toBe(200);
			expect(headRes.headers.get("content-encoding")).toBe("gzip");
			expect(headRes.headers.get("content-length")).toBe(
				String(gzipped.length),
			);
			expect(await headRes.text()).toBe("");
		} finally {
			await stopServer(customWeb);
			await stopServer(customBackend);
		}
	});
});

// Spec: specs/web-infrastructure.md § "API Proxy" (WEBPROXY-003)
describe("getRequestBody", () => {
	function makeFakeIncomingMessage() {
		const stream = new PassThrough() as PassThrough & {
			headers: http.IncomingHttpHeaders;
			complete: boolean;
		};
		stream.headers = {};
		stream.complete = false;
		return stream;
	}

	it("resolves on normal completion and removes listeners even when close follows end", async () => {
		const req = makeFakeIncomingMessage();
		const promise = getRequestBody(req as unknown as http.IncomingMessage);

		req.write(Buffer.from("hello "));
		req.complete = true;
		req.emit("close");
		req.end(Buffer.from("world"));

		const result = await promise;
		expect(result.toString("utf8")).toBe("hello world");
		expect(req.listenerCount("data")).toBe(0);
		expect(req.listenerCount("end")).toBe(0);
		expect(req.listenerCount("error")).toBe(0);
		expect(req.listenerCount("close")).toBe(0);
	});

	it("rejects on premature close when !req.complete and removes listeners", async () => {
		const req = makeFakeIncomingMessage();
		const promise = getRequestBody(req as unknown as http.IncomingMessage);

		req.write("partial");
		req.destroy();

		await expect(promise).rejects.toThrow(/request aborted/);
		expect(req.listenerCount("data")).toBe(0);
		expect(req.listenerCount("end")).toBe(0);
		expect(req.listenerCount("error")).toBe(0);
		expect(req.listenerCount("close")).toBe(0);
	});

	it("rejects immediately when req is already destroyed and incomplete", async () => {
		const req = makeFakeIncomingMessage();
		req.destroy();

		await expect(
			getRequestBody(req as unknown as http.IncomingMessage),
		).rejects.toThrow(/request aborted/);
		expect(req.listenerCount("data")).toBe(0);
		expect(req.listenerCount("close")).toBe(0);
	});

	it("rejects with PayloadTooLargeError on oversized stream and removes listeners", async () => {
		const req = makeFakeIncomingMessage();
		const promise = getRequestBody(req as unknown as http.IncomingMessage, 5);

		req.write("123456");

		await expect(promise).rejects.toBeInstanceOf(PayloadTooLargeError);
		expect(req.listenerCount("data")).toBe(0);
		expect(req.listenerCount("end")).toBe(0);
		expect(req.listenerCount("error")).toBe(0);
		expect(req.listenerCount("close")).toBe(0);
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
