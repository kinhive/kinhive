import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import path from "node:path";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";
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

const HOP_BY_HOP_HEADERS = new Set([
	"connection",
	"keep-alive",
	"proxy-authenticate",
	"proxy-authorization",
	"te",
	"trailer",
	"trailers",
	"transfer-encoding",
	"upgrade",
]);

const STRIPPED_REQUEST_HEADERS = new Set(["host", "content-length", "expect"]);

const STATIC_MIME_TYPES: Record<string, string> = {
	".html": "text/html",
	".js": "application/javascript",
	".mjs": "application/javascript",
	".css": "text/css",
	".json": "application/json",
	".svg": "image/svg+xml",
	".png": "image/png",
	".wasm": "application/wasm",
	".ico": "image/x-icon",
	".txt": "text/plain",
};

export const DEFAULT_PROXY_TIMEOUT_MS = 30_000;
export const MAX_PROXY_BODY_BYTES = 2 * 1024 * 1024;

export interface WebServerOptions {
	proxyTimeoutMs?: number;
	/** Invoked once the upstream response headers are received. */
	onUpstreamHeaders?: (headers: http.IncomingHttpHeaders) => void;
}

export class PayloadTooLargeError extends Error {
	constructor() {
		super("payload too large");
		this.name = "PayloadTooLargeError";
	}
}

function parseConnectionTokens(
	connectionHeader: string | string[] | null | undefined,
): Set<string> {
	const tokens = new Set<string>();
	if (!connectionHeader) return tokens;
	const raw = Array.isArray(connectionHeader)
		? connectionHeader.join(",")
		: connectionHeader;
	for (const part of raw.split(",")) {
		const token = part.trim().toLowerCase();
		if (token) {
			tokens.add(token);
		}
	}
	return tokens;
}

function forwardRequestHeaders(
	incoming: http.IncomingHttpHeaders,
): Record<string, string> {
	const connectionTokens = parseConnectionTokens(incoming.connection);
	const out: Record<string, string> = {};
	for (const [key, value] of Object.entries(incoming)) {
		if (value === undefined) continue;
		const lower = key.toLowerCase();
		if (
			STRIPPED_REQUEST_HEADERS.has(lower) ||
			HOP_BY_HOP_HEADERS.has(lower) ||
			connectionTokens.has(lower)
		) {
			continue;
		}
		out[key] = Array.isArray(value) ? value.join(", ") : value;
	}
	return out;
}

function createDecompressor(encodingHeader: string | string[] | undefined) {
	if (!encodingHeader) return null;
	const enc = (
		Array.isArray(encodingHeader) ? encodingHeader.join(",") : encodingHeader
	)
		.trim()
		.toLowerCase();
	if (!enc || enc === "identity") return null;
	if (enc === "gzip" || enc === "x-gzip") return zlib.createGunzip();
	if (enc === "deflate") return zlib.createInflate();
	if (enc === "br") return zlib.createBrotliDecompress();
	if (enc === "zstd" && typeof zlib.createZstdDecompress === "function") {
		return zlib.createZstdDecompress();
	}
	return null;
}

function forwardResponseHeaders(
	upstreamHeaders: http.IncomingHttpHeaders,
	willDecompress: boolean,
): http.OutgoingHttpHeaders {
	const connectionTokens = parseConnectionTokens(upstreamHeaders.connection);
	const out: http.OutgoingHttpHeaders = {};

	for (const [key, value] of Object.entries(upstreamHeaders)) {
		if (value === undefined) continue;
		const lower = key.toLowerCase();
		if (
			lower === "set-cookie" ||
			HOP_BY_HOP_HEADERS.has(lower) ||
			connectionTokens.has(lower)
		) {
			continue;
		}
		if (
			willDecompress &&
			(lower === "content-encoding" || lower === "content-length")
		) {
			continue;
		}
		out[key] = value;
	}

	if (
		!connectionTokens.has("set-cookie") &&
		upstreamHeaders["set-cookie"] &&
		upstreamHeaders["set-cookie"].length > 0
	) {
		out["set-cookie"] = upstreamHeaders["set-cookie"];
	}

	return out;
}

function waitForDrainOrClose(
	res: http.ServerResponse,
	signal: AbortSignal,
): Promise<void> {
	if (res.destroyed || res.writableEnded || signal.aborted) {
		return Promise.resolve();
	}
	return new Promise((resolve) => {
		const cleanup = () => {
			res.off("drain", onDone);
			res.off("close", onDone);
			res.off("error", onDone);
			signal.removeEventListener("abort", onDone);
		};
		const onDone = () => {
			cleanup();
			resolve();
		};
		res.on("drain", onDone);
		res.on("close", onDone);
		res.on("error", onDone);
		signal.addEventListener("abort", onDone, { once: true });
	});
}

function getStaticMimeType(filePath: string): string {
	return (
		STATIC_MIME_TYPES[path.extname(filePath).toLowerCase()] ?? "text/plain"
	);
}

function sendStaticError(
	res: http.ServerResponse,
	status: number,
	message: string,
) {
	if (!res.headersSent && !res.writableEnded && !res.destroyed) {
		res.writeHead(status, { "Content-Type": "text/plain" });
		res.end(message);
	} else if (!res.destroyed) {
		res.destroy();
	}
}

export function createWebServer(
	backendStatsUrl: string,
	publicDir = defaultPublicDir(),
	options: WebServerOptions = {},
) {
	const proxyTimeoutMs = options.proxyTimeoutMs ?? DEFAULT_PROXY_TIMEOUT_MS;
	const httpAgent = new http.Agent({ keepAlive: true });
	const httpsAgent = new https.Agent({ keepAlive: true });

	const server = http.createServer(async (req, res) => {
		try {
			// Proxy API requests to backend
			if (req.url && /^\/api(?:\/|$)/.test(req.url)) {
				const backendUrl = `${backendStatsUrl}${req.url}`;
				let body: Buffer | undefined;
				if (req.method !== "GET" && req.method !== "HEAD") {
					try {
						body = await getRequestBody(req);
					} catch (error) {
						if (res.headersSent || res.writableEnded || res.destroyed) {
							if (!res.destroyed && !res.writableEnded) {
								res.destroy();
							}
							return;
						}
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

				if (res.destroyed || res.writableEnded) {
					return;
				}

				const abortController = new AbortController();
				let clientAborted = false;
				let timedOut = false;
				let timeoutId: ReturnType<typeof setTimeout> | undefined;
				let upstreamReq: http.ClientRequest | null = null;
				let upstreamRes: http.IncomingMessage | null = null;
				let upstreamStream:
					| (NodeJS.ReadableStream & {
							destroyed?: boolean;
							destroy: (err?: Error) => void;
					  })
					| null = null;

				const abortUpstream = (err: Error) => {
					abortController.abort(err);
					if (upstreamStream && !upstreamStream.destroyed) {
						upstreamStream.destroy(err);
					}
					if (upstreamRes && !upstreamRes.complete && !upstreamRes.destroyed) {
						upstreamRes.destroy(err);
					}
					if (
						(!upstreamRes || !upstreamRes.complete) &&
						upstreamReq &&
						!upstreamReq.destroyed
					) {
						upstreamReq.destroy(err);
					}
				};

				const abortForClient = () => {
					if (clientAborted) return;
					clientAborted = true;
					if (timeoutId !== undefined) {
						clearTimeout(timeoutId);
						timeoutId = undefined;
					}
					abortUpstream(new Error("client disconnected"));
				};

				const onResClose = () => {
					if (!res.writableFinished) {
						abortForClient();
					}
				};

				const onReqClose = () => {
					if (!req.complete) {
						abortForClient();
					}
				};

				res.on("close", onResClose);
				req.on("close", onReqClose);

				if (Number.isFinite(proxyTimeoutMs) && proxyTimeoutMs > 0) {
					timeoutId = setTimeout(() => {
						timeoutId = undefined;
						timedOut = true;
						abortUpstream(new Error("upstream request timeout"));
					}, proxyTimeoutMs);
				}

				try {
					if ((req.destroyed && !req.complete) || res.destroyed) {
						abortForClient();
					}

					const targetUrl = new URL(backendUrl);
					const isHttps = targetUrl.protocol === "https:";
					const requestFn = isHttps ? https.request : http.request;
					const agent = isHttps ? httpsAgent : httpAgent;
					const reqHeaders = forwardRequestHeaders(req.headers);
					if (body !== undefined) {
						reqHeaders["content-length"] = String(body.byteLength);
					}

					if (abortController.signal.aborted) {
						throw abortController.signal.reason;
					}

					const createdReq = requestFn(targetUrl, {
						method: req.method,
						headers: reqHeaders,
						agent,
					});
					upstreamReq = createdReq;

					upstreamRes = await new Promise<http.IncomingMessage>(
						(resolve, reject) => {
							let settled = false;
							const settleResolve = (msg: http.IncomingMessage) => {
								if (settled) return;
								settled = true;
								abortController.signal.removeEventListener("abort", onAbort);
								resolve(msg);
							};
							const settleReject = (err: unknown) => {
								if (settled) return;
								settled = true;
								abortController.signal.removeEventListener("abort", onAbort);
								reject(err);
							};
							const onAbort = () => {
								settleReject(abortController.signal.reason);
							};
							abortController.signal.addEventListener("abort", onAbort, {
								once: true,
							});

							createdReq.on("response", settleResolve);
							createdReq.on("error", settleReject);
							if (body !== undefined) {
								createdReq.end(body);
							} else {
								createdReq.end();
							}
						},
					);

					options.onUpstreamHeaders?.(upstreamRes.headers);

					const status = upstreamRes.statusCode ?? 502;
					const noBodyStatus =
						req.method === "HEAD" ||
						status === 204 ||
						status === 304 ||
						(status >= 100 && status < 200);
					const decompressor = noBodyStatus
						? null
						: createDecompressor(upstreamRes.headers["content-encoding"]);

					const currentUpstreamRes = upstreamRes;
					currentUpstreamRes.on("error", (err) => {
						if (decompressor && !decompressor.destroyed) {
							decompressor.destroy(err);
						}
					});
					if (decompressor) {
						decompressor.on("error", () => {});
					}

					if (clientAborted || res.destroyed || res.writableEnded) {
						if (!currentUpstreamRes.complete && !currentUpstreamRes.destroyed) {
							currentUpstreamRes.destroy();
						}
						if (!res.destroyed && !res.writableEnded) {
							res.destroy();
						}
						return;
					}

					res.writeHead(
						status,
						forwardResponseHeaders(
							currentUpstreamRes.headers,
							decompressor !== null,
						),
					);

					if (!noBodyStatus) {
						if (decompressor) {
							currentUpstreamRes.pipe(decompressor);
							upstreamStream = decompressor;
						} else {
							upstreamStream = currentUpstreamRes;
						}

						for await (const chunk of upstreamStream) {
							if (abortController.signal.aborted || res.destroyed) {
								if (!upstreamStream.destroyed) {
									upstreamStream.destroy();
								}
								if (timedOut) {
									throw abortController.signal.reason;
								}
								break;
							}
							const canContinue = res.write(chunk);
							if (
								!canContinue &&
								!res.destroyed &&
								!abortController.signal.aborted
							) {
								await waitForDrainOrClose(res, abortController.signal);
								if (timedOut) {
									if (!upstreamStream.destroyed) {
										upstreamStream.destroy();
									}
									throw abortController.signal.reason;
								}
							}
						}
					} else {
						currentUpstreamRes.resume();
					}

					if (timedOut) {
						throw abortController.signal.reason;
					}

					if (!res.writableEnded && !res.destroyed && !clientAborted) {
						res.end();
					} else if ((clientAborted || res.destroyed) && !res.destroyed) {
						res.destroy();
					}
				} catch (error) {
					if (upstreamStream && !upstreamStream.destroyed) {
						upstreamStream.destroy();
					}
					if (upstreamRes && !upstreamRes.complete && !upstreamRes.destroyed) {
						upstreamRes.destroy();
					}
					if (
						(!upstreamRes || !upstreamRes.complete) &&
						upstreamReq &&
						!upstreamReq.destroyed
					) {
						upstreamReq.destroy();
					}
					if (clientAborted && !timedOut) {
						if (!res.destroyed) {
							res.destroy();
						}
						return;
					}
					console.error("[web-proxy] upstream backend request failed", error);
					if (res.headersSent) {
						if (!res.destroyed) {
							res.destroy();
						}
					} else if (!res.writableEnded && !res.destroyed) {
						res.writeHead(502, { "Content-Type": "application/json" });
						res.end(JSON.stringify({ error: "bad gateway" }));
					}
				} finally {
					if (timeoutId !== undefined) {
						clearTimeout(timeoutId);
						timeoutId = undefined;
					}
					res.off("close", onResClose);
					req.off("close", onReqClose);
				}
				return;
			}

			// Serve index.html for root
			const pagePath = (req.url || "/").split(/[?#]/, 1)[0] ?? "/";
			if (pagePath === "/" || pagePath === "/index.html") {
				const root = path.resolve(publicDir);
				const indexPath = path.join(root, "index.html");
				let html: string;
				try {
					const canonicalRoot = fs.realpathSync(root);
					const canonicalPrefix = canonicalRoot.endsWith(path.sep)
						? canonicalRoot
						: canonicalRoot + path.sep;
					fs.lstatSync(indexPath);
					let canonicalIndex: string;
					try {
						canonicalIndex = fs.realpathSync(indexPath);
					} catch (linkError) {
						const linkCode = (linkError as NodeJS.ErrnoException).code;
						if (
							linkCode === "ENOENT" ||
							linkCode === "ENOTDIR" ||
							linkCode === "ELOOP"
						) {
							sendStaticError(res, 404, "Not found");
							return;
						}
						throw linkError;
					}
					if (!canonicalIndex.startsWith(canonicalPrefix)) {
						sendStaticError(res, 404, "Not found");
						return;
					}
					html = fs.readFileSync(canonicalIndex, "utf-8");
				} catch (error) {
					if ((error as NodeJS.ErrnoException).code === "ENOENT") {
						html =
							"<html><body><h1>Web Stats (build client first)</h1></body></html>";
					} else {
						console.error("[web-proxy] failed to read index.html", error);
						sendStaticError(res, 500, "Internal server error");
						return;
					}
				}
				if (!res.headersSent && !res.writableEnded && !res.destroyed) {
					res.writeHead(200, { "Content-Type": "text/html" });
					res.end(html);
				}
				return;
			}

			// Serve static files from public/dist
			const filePath = resolveStaticFile(publicDir, req.url || "");
			if (filePath) {
				let stat: fs.Stats | null = null;
				try {
					stat = fs.statSync(filePath);
				} catch (error) {
					const code = (error as NodeJS.ErrnoException).code;
					if (code !== "ENOENT" && code !== "ENOTDIR") {
						console.error("[web-proxy] failed to stat static file", error);
						sendStaticError(res, 500, "Internal server error");
						return;
					}
				}

				if (stat?.isFile()) {
					if (res.destroyed || res.writableEnded) {
						return;
					}
					const contentType = getStaticMimeType(filePath);
					const stream = fs.createReadStream(filePath);
					const onResClose = () => {
						if (!res.writableFinished && !stream.destroyed) {
							stream.destroy();
						}
					};
					res.once("close", onResClose);
					stream.once("close", () => {
						res.off("close", onResClose);
					});
					stream.once("open", () => {
						if (res.destroyed || res.writableEnded) {
							stream.destroy();
							return;
						}
						res.writeHead(200, { "Content-Type": contentType });
						stream.pipe(res);
					});
					stream.once("error", (error) => {
						res.off("close", onResClose);
						const code = (error as NodeJS.ErrnoException).code;
						if (!res.headersSent && !res.writableEnded && !res.destroyed) {
							if (code === "ENOENT" || code === "ENOTDIR") {
								res.writeHead(404);
								res.end("Not found");
							} else {
								console.error("[web-proxy] failed to read static file", error);
								res.writeHead(500, { "Content-Type": "text/plain" });
								res.end("Internal server error");
							}
						} else {
							console.error("[web-proxy] static file stream error", error);
							if (!res.destroyed) {
								res.destroy();
							}
						}
					});
					return;
				}
			}

			if (!res.headersSent && !res.writableEnded && !res.destroyed) {
				res.writeHead(404);
				res.end("Not found");
			}
		} catch (error) {
			console.error("[web-proxy] unhandled request error", error);
			sendStaticError(res, 500, "Internal server error");
		}
	});

	server.on("close", () => {
		httpAgent.destroy();
		httpsAgent.destroy();
	});

	return server;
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

	if (req.errored) {
		return Promise.reject(req.errored);
	}
	if (req.destroyed && !req.complete) {
		return Promise.reject(new Error("request aborted"));
	}

	return new Promise((resolve, reject) => {
		const chunks: Buffer[] = [];
		let total = 0;
		let settled = false;

		const cleanup = () => {
			req.off("data", onData);
			req.off("end", onEnd);
			req.off("error", onError);
			req.off("close", onClose);
		};

		const onData = (chunk: Buffer | string) => {
			if (settled) return;
			const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
			total += buf.length;
			if (total > maxBytes) {
				settled = true;
				cleanup();
				req.resume();
				reject(new PayloadTooLargeError());
				return;
			}
			chunks.push(buf);
		};

		const onEnd = () => {
			if (settled) return;
			settled = true;
			cleanup();
			resolve(Buffer.concat(chunks, total));
		};

		const onError = (err: Error) => {
			if (settled) return;
			settled = true;
			cleanup();
			reject(err);
		};

		const onClose = () => {
			if (settled || req.complete) return;
			settled = true;
			cleanup();
			reject(new Error("request aborted"));
		};

		req.on("data", onData);
		req.on("end", onEnd);
		req.on("error", onError);
		req.on("close", onClose);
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
