import { createTRPCClient, httpBatchLink } from "@trpc/client";
import { initTRPC } from "@trpc/server";
import { z } from "zod";
import type { SeederRouter } from "../../../seeder/src/trpc.mts";
import { SeederStatsSchema } from "../../../seeder/src/trpc.mts";
import type { TrackerRouter } from "../../../tracker/src/trpc.mts";
import { TrackerStatsSchema } from "../../../tracker/src/trpc.mts";

const t = initTRPC.create();

export const WebStatsSchema = z.object({
	tracker: TrackerStatsSchema,
	seeder: SeederStatsSchema,
});

export type WebStats = z.infer<typeof WebStatsSchema>;

export function createWebRouter(
	trackerStatsUrl: string,
	seederStatsUrl: string,
) {
	const trackerClient = createTRPCClient<TrackerRouter>({
		links: [httpBatchLink({ url: trackerStatsUrl })],
	});

	const seederClient = createTRPCClient<SeederRouter>({
		links: [httpBatchLink({ url: seederStatsUrl })],
	});

	return t.router({
		stats: t.procedure.output(WebStatsSchema).query(async () => {
			const [trackerStats, seederStats] = await Promise.all([
				trackerClient.stats.query(),
				seederClient.stats.query(),
			]);
			return {
				tracker: trackerStats,
				seeder: seederStats,
			};
		}),
	});
}

export type WebRouter = ReturnType<typeof createWebRouter>;
