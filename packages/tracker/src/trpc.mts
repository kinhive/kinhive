import { initTRPC } from '@trpc/server';
import { createHTTPServer } from '@trpc/server/adapters/standalone';
import { z } from 'zod';

interface SwarmStats { complete: number; incomplete: number }
interface TrackerServer { torrents: Record<string, SwarmStats> }

const t = initTRPC.create();

export const TrackerStatsSchema = z.object({
  torrentsCount: z.number(),
  torrents: z.array(
    z.object({
      infoHash: z.string(),
      complete: z.number(),
      incomplete: z.number(),
    }),
  ),
});

export type TrackerStats = z.infer<typeof TrackerStatsSchema>;

export const trackerRouter = t.router({
  stats: t.procedure.output(TrackerStatsSchema).query(({ ctx }) => {
    const trackerServer = (ctx as { trackerServer: TrackerServer }).trackerServer;
    const torrentsObj: Record<string, SwarmStats> = trackerServer?.torrents || {};
    const entries = Object.entries(torrentsObj) as Array<[string, SwarmStats]>;
    return {
      torrentsCount: entries.length,
      torrents: entries.map(([infoHash, swarm]) => ({
        infoHash,
        complete: swarm?.complete || 0,
        incomplete: swarm?.incomplete || 0,
      })),
    };
  }),
});

export type TrackerRouter = typeof trackerRouter;

export function createTrackerStatsServer(trackerServer: TrackerServer, port: number) {
  return createHTTPServer({
    router: trackerRouter,
    createContext: () => ({ trackerServer }),
  }).listen(port);
}
