import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import dotenv from "dotenv";

// Load environment file based on NODE_ENV
const envFile = process.env.NODE_ENV === "test" ? ".env.test" : ".env.local";
if (!process.env.WEB_PORT) {
	dotenv.config({ path: path.resolve(process.cwd(), envFile) });
}

function loadEnv() {
	const webPort = process.env.WEB_PORT && parseInt(process.env.WEB_PORT, 10);
	if (!webPort || Number.isNaN(webPort) || webPort <= 0 || webPort > 65535) {
		throw new Error("WEB_PORT must be a valid port number between 1 and 65535");
	}

	const backendStatsPort =
		process.env.BACKEND_STATS_PORT &&
		parseInt(process.env.BACKEND_STATS_PORT, 10);
	if (
		!backendStatsPort ||
		Number.isNaN(backendStatsPort) ||
		backendStatsPort <= 0 ||
		backendStatsPort > 65535
	) {
		throw new Error(
			"BACKEND_STATS_PORT must be a valid port number between 1 and 65535",
		);
	}

	return { webPort, backendStatsPort };
}

const HOSTNAME_OR_IP = /^[A-Za-z0-9._~:-]+$/;

/**
 * Resolve the web server bind address. Unset falls back to loopback; a set but
 * empty value is an explicit opt-in to all interfaces; any other value is the
 * literal address to bind (an IPv6 literal may arrive bracketed).
 */
export function parseWebHost(raw: string | undefined): string | undefined {
	if (raw === undefined) {
		return "127.0.0.1";
	}
	const host = raw.trim();
	if (!host) {
		return undefined;
	}
	const bare = host.replace(/^\[(.*)\]$/, "$1");
	if (!HOSTNAME_OR_IP.test(bare)) {
		throw new Error(
			`WEB_HOST "${host}" is not a valid host name or IP literal`,
		);
	}
	return bare;
}

export function parseBackendStatsHost(raw: string | undefined): string {
	const entries = (raw ?? "")
		.split(/[,\s]+/)
		.map((entry) => entry.trim())
		.filter((entry) => entry.length > 0);
	const host = entries[0];
	if (!host) {
		return "localhost";
	}
	if (/[/?#@[\]]/.test(host.replace(/^\[.*\]$/, ""))) {
		throw new Error(
			`BACKEND_STATS_HOST entry "${host}" is not a valid host name or IP literal`,
		);
	}
	return host.includes(":") ? `[${host.replace(/^\[|\]$/g, "")}]` : host;
}

function defaultPublicDir() {
	return path.join(path.dirname(fileURLToPath(import.meta.url)), "../public");
}

function resolveStaticFile(
	publicDir: string,
	requestUrl: string,
): string | null {
	const pathname = requestUrl.split(/[?#]/, 1)[0] ?? "";
	let decoded: string;
	try {
		decoded = decodeURIComponent(pathname);
	} catch {
		return null;
	}
	if (decoded.includes("\0")) {
		return null;
	}

	const root = path.resolve(publicDir);
	const resolved = path.resolve(root, `.${decoded}`);
	const rootPrefix = root.endsWith(path.sep) ? root : root + path.sep;
	if (!resolved.startsWith(rootPrefix)) {
		return null;
	}

	try {
		const canonicalRoot = fs.realpathSync(root);
		const canonicalFile = fs.realpathSync(resolved);
		const canonicalPrefix = canonicalRoot.endsWith(path.sep)
			? canonicalRoot
			: canonicalRoot + path.sep;
		if (!canonicalFile.startsWith(canonicalPrefix)) {
			return null;
		}
		return canonicalFile;
	} catch {
		return null;
	}
}

const HOP_BY_HOP_REQUEST_HEADERS = new Set([
	"connection",
	"content-length",
	"host",
	"keep-alive",
	"proxy-authenticate",
	"proxy-authorization",
	"te",
	"trailer",
	"transfer-encoding",
	"upgrade",
]);

export const MAX_PROXY_BODY_BYTES = 2 * 1024 * 1024;

export class PayloadTooLargeError extends Error {
	constructor() {
		super("payload too large");
		this.name = "PayloadTooLargeError";
	}
}

function forwardRequestHeaders(
	incoming: http.IncomingHttpHeaders,
): Record<string, string> {
	const out: Record<string, string> = {};
	for (const [key, value] of Object.entries(incoming)) {
		if (value === undefined) continue;
		if (HOP_BY_HOP_REQUEST_HEADERS.has(key.toLowerCase())) continue;
		out[key] = Array.isArray(value) ? value.join(", ") : value;
	}
	return out;
}

export function createWebServer(
	backendStatsUrl: string,
	publicDir = defaultPublicDir(),
) {
	return http.createServer(async (req, res) => {
		// Proxy API requests to backend
		if (req.url && /^\/api(?:\/|$)/.test(req.url)) {
			const backendUrl = `${backendStatsUrl}${req.url}`;
			let body: Buffer | undefined;
			if (req.method !== "GET" && req.method !== "HEAD") {
				try {
					body = await getRequestBody(req);
				} catch (error) {
					if (error instanceof PayloadTooLargeError) {
						res.writeHead(413, { "Content-Type": "application/json" });
						res.end(JSON.stringify({ error: "payload too large" }));
						return;
					}
					console.error("[web-proxy] failed to read request body", error);
					res.writeHead(400, { "Content-Type": "application/json" });
					res.end(JSON.stringify({ error: "bad request" }));
					return;
				}
			}

			try {
				const response = await fetch(backendUrl, {
					method: req.method,
					headers: forwardRequestHeaders(req.headers),
					body: body ? new Uint8Array(body) : undefined,
				});
				const headers: Record<string, string> = {};
				response.headers.forEach((value, key) => {
					headers[key] = value;
				});
				res.writeHead(response.status, headers);
				if (response.body) {
					const reader = response.body.getReader();
					while (true) {
						const { done, value } = await reader.read();
						if (done) break;
						res.write(value);
					}
				}
				res.end();
			} catch (error) {
				console.error("[web-proxy] upstream backend request failed", error);
				if (res.headersSent) {
					res.destroy();
				} else {
					res.writeHead(502, { "Content-Type": "application/json" });
					res.end(JSON.stringify({ error: "bad gateway" }));
				}
			}
			return;
		}

		// Serve index.html for root
		const pagePath = (req.url || "/").split(/[?#]/, 1)[0] ?? "/";
		if (pagePath === "/" || pagePath === "/index.html") {
			const indexPath = path.join(publicDir, "index.html");
			const html = fs.existsSync(indexPath)
				? fs.readFileSync(indexPath, "utf-8")
				: "<html><body><h1>Web Stats (build client first)</h1></body></html>";
			res.writeHead(200, { "Content-Type": "text/html" });
			res.end(html);
			return;
		}

		// Serve static files from public/dist
		const filePath = resolveStaticFile(publicDir, req.url || "");
		if (filePath && fs.statSync(filePath).isFile()) {
			const ext = path.extname(filePath);
			const contentType =
				ext === ".js"
					? "application/javascript"
					: ext === ".css"
						? "text/css"
						: "text/plain";
			res.writeHead(200, { "Content-Type": contentType });
			fs.createReadStream(filePath).pipe(res);
			return;
		}

		res.writeHead(404);
		res.end("Not found");
	});
}

export function startWebServerFromEnv() {
	const { webPort, backendStatsPort } = loadEnv();
	const webHost = parseWebHost(process.env.WEB_HOST);
	const backendStatsHost = parseBackendStatsHost(
		process.env.BACKEND_STATS_HOST,
	);
	const backendStatsUrl = `http://${backendStatsHost}:${backendStatsPort}`;
	const server = createWebServer(backendStatsUrl);

	const onListening = () => {
		console.log(
			`Web server listening on http://${webHost ?? "<all interfaces>"}:${webPort}`,
		);
		console.log(`Proxying /api to backend at ${backendStatsUrl}`);
	};
	if (webHost) {
		server.listen(webPort, webHost, onListening);
	} else {
		server.listen(webPort, onListening);
	}

	return server;
}

function isMainModule() {
	if (!process.argv[1]) return false;
	return path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
}

export function getRequestBody(
	req: http.IncomingMessage,
	maxBytes = MAX_PROXY_BODY_BYTES,
): Promise<Buffer> {
	const declaredLength = req.headers["content-length"];
	if (declaredLength !== undefined) {
		const parsed = Number.parseInt(declaredLength, 10);
		if (!Number.isNaN(parsed) && parsed > maxBytes) {
			req.resume();
			return Promise.reject(new PayloadTooLargeError());
		}
	}

	return new Promise((resolve, reject) => {
		const chunks: Buffer[] = [];
		let total = 0;
		let settled = false;

		req.on("data", (chunk: Buffer | string) => {
			if (settled) return;
			const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
			total += buf.length;
			if (total > maxBytes) {
				settled = true;
				req.resume();
				reject(new PayloadTooLargeError());
				return;
			}
			chunks.push(buf);
		});
		req.on("end", () => {
			if (settled) return;
			settled = true;
			resolve(Buffer.concat(chunks, total));
		});
		req.on("error", (err) => {
			if (settled) return;
			settled = true;
			reject(err);
		});
	});
}

if (isMainModule()) {
	try {
		startWebServerFromEnv();
	} catch (err) {
		console.error(err);
		process.exit(1);
	}
}
