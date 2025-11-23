import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { nodeHTTPRequestHandler } from "@trpc/server/adapters/node-http";
import dotenv from "dotenv";
import { createWebRouter } from "./trpc/router.mts";

dotenv.config({ path: path.resolve(process.cwd(), ".env") });

function loadEnv() {
	const webPort = process.env.WEB_PORT && parseInt(process.env.WEB_PORT, 10);
	if (!webPort || Number.isNaN(webPort) || webPort <= 0 || webPort > 65535) {
		throw new Error("WEB_PORT must be a valid port number between 1 and 65535");
	}

	const trackerStatsPort =
		process.env.TRACKER_STATS_PORT &&
		parseInt(process.env.TRACKER_STATS_PORT, 10);
	if (
		!trackerStatsPort ||
		Number.isNaN(trackerStatsPort) ||
		trackerStatsPort <= 0 ||
		trackerStatsPort > 65535
	) {
		throw new Error(
			"TRACKER_STATS_PORT must be a valid port number between 1 and 65535",
		);
	}

	const seederStatsPort =
		process.env.SEEDER_STATS_PORT &&
		parseInt(process.env.SEEDER_STATS_PORT, 10);
	if (
		!seederStatsPort ||
		Number.isNaN(seederStatsPort) ||
		seederStatsPort <= 0 ||
		seederStatsPort > 65535
	) {
		throw new Error(
			"SEEDER_STATS_PORT must be a valid port number between 1 and 65535",
		);
	}

	return { webPort, trackerStatsPort, seederStatsPort };
}

async function main() {
	const { webPort, trackerStatsPort, seederStatsPort } = loadEnv();

	const trackerStatsUrl = `http://localhost:${trackerStatsPort}`;
	const seederStatsUrl = `http://localhost:${seederStatsPort}`;

	const appRouter = createWebRouter(trackerStatsUrl, seederStatsUrl);

	// Wrap to serve static files
	const publicDir = path.join(
		path.dirname(fileURLToPath(import.meta.url)),
		"../public",
	);

	const server = http.createServer(async (req, res) => {
		// Serve tRPC on /trpc
		if (req.url?.startsWith("/trpc")) {
			// Extract procedure path after /trpc/ (e.g. /trpc/stats -> stats)
			const procPath = req.url.replace(/^\/trpc\/?/, "").split("?")[0];
			return nodeHTTPRequestHandler({
				router: appRouter,
				req,
				res,
				path: procPath, // tRPC expects the procedure path only
			});
		}

		// Serve index.html for root
		if (req.url === "/" || req.url === "/index.html") {
			const indexPath = path.join(publicDir, "index.html");
			const html = fs.existsSync(indexPath)
				? fs.readFileSync(indexPath, "utf-8")
				: "<html><body><h1>Web Stats (build client first)</h1></body></html>";
			res.writeHead(200, { "Content-Type": "text/html" });
			res.end(html);
			return;
		}

		// Serve static files from public/dist
		const filePath = path.join(publicDir, req.url || "");
		if (fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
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

	server.listen(webPort, () => {
		console.log(`Web server listening on http://localhost:${webPort}`);
	});
}

main().catch((err) => {
	console.error(err);
	process.exit(1);
});
