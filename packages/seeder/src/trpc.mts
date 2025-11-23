import { initTRPC } from '@trpc/server';
import { createHTTPServer } from '@trpc/server/adapters/standalone';
import { z } from 'zod';

interface SeedTorrent { name: string; infoHash: string; downloaded: number; uploaded: number; ratio: number; numPeers: number }
interface SeederInstance { client: { torrents: SeedTorrent[] } }

export const SeederStatsSchema = z.object({
  seedsCount: z.number(),
  seeds: z.array(
    z.object({
      name: z.string(),
      infoHash: z.string(),
      downloaded: z.number(),
      uploaded: z.number(),
      ratio: z.number(),
      numPeers: z.number(),
    }),
  ),
});

export type SeederStats = z.infer<typeof SeederStatsSchema>;

const t = initTRPC.create();

export const seederRouter = t.router({
  stats: t.procedure.output(SeederStatsSchema).query(({ ctx }) => {
    const seeder = (ctx as { seeder: SeederInstance }).seeder;
    const client = seeder?.client;
    const torrents: SeedTorrent[] = client?.torrents || [];
    return {
      seedsCount: torrents.length,
      seeds: torrents.map((torrent) => ({
        name: torrent.name,
        infoHash: torrent.infoHash,
        downloaded: torrent.downloaded,
        uploaded: torrent.uploaded,
        ratio: torrent.ratio,
        numPeers: torrent.numPeers,
      })),
    };
  }),
});

export type SeederRouter = typeof seederRouter;

export function createSeederStatsServer(seeder: SeederInstance, port: number) {
  return createHTTPServer({
    router: seederRouter,
    createContext: () => ({ seeder }),
  }).listen(port);
}
