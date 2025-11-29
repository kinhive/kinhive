import { initTRPC } from '@trpc/server';
import { createHTTPServer } from '@trpc/server/adapters/standalone';
import { z } from 'zod';
import type { Seeder } from './Seeder.mts';

interface PeerValue { type: string; complete: boolean; peerId: string; ip: string; port: number }
interface PeerData { value: PeerValue; modified: number; next: string | null; prev: string | null }
interface PeersCache { cache: Record<string, PeerData> }
interface SwarmStats { complete: number; incomplete: number; peers?: PeersCache }
interface TrackerServer { torrents: Record<string, SwarmStats> }
interface TorrentFile { path: string; name: string; length: number }
interface SeedTorrent { name: string; infoHash: string; magnetURI: string; downloaded: number; uploaded: number; ratio: number; numPeers: number; files: TorrentFile[]; length?: number }
interface SeederInstance { client?: { torrents: SeedTorrent[] } }

const t = initTRPC.create();

export const BackendStatsSchema = z.object({
  torrentsCount: z.number(),
  torrents: z.array(
    z.object({
      infoHash: z.string(),
      name: z.string().optional(),
      magnetURI: z.string().optional(),
      complete: z.number(),
      incomplete: z.number(),
      downloaded: z.number().optional(),
      uploaded: z.number().optional(),
      ratio: z.number().optional(),
      numPeers: z.number().optional(),
    }),
  ),
});

export type BackendStats = z.infer<typeof BackendStatsSchema>;

export const backendRouter = t.router({
  search: t.procedure
    .input(z.object({ query: z.string() }))
    .output(z.array(z.string()))
    .query(({ input, ctx }) => {
      const { seeder } = ctx as { seeder: Seeder };
      if (!input.query) return [];
      const results = seeder.search(input.query);
      return results.map((r) => r.infoHash as string);
    }),
  torrentDetails: t.procedure
    .input(z.object({ infoHash: z.string() }))
    .output(z.object({
      infoHash: z.string(),
      name: z.string(),
      magnetURI: z.string(),
      files: z.array(z.object({
        path: z.string(),
        name: z.string(),
        length: z.number(),
      })),
      downloaded: z.number(),
      uploaded: z.number(),
      ratio: z.number(),
      numPeers: z.number(),
    }))
    .query(({ input, ctx }) => {
      const { seeder } = ctx as { seeder: SeederInstance };
      const torrent = seeder.client?.torrents.find(
        t => t.infoHash === input.infoHash
      );
      if (!torrent) {
        throw new Error('Torrent not found');
      }
      // Calculate ratio correctly: uploaded / downloaded
      const ratio = torrent.downloaded > 0 ? torrent.uploaded / torrent.downloaded : 0;
      return {
        infoHash: torrent.infoHash,
        name: torrent.name,
        magnetURI: torrent.magnetURI,
        files: torrent.files.map(f => ({
          path: f.path,
          name: f.name,
          length: f.length,
        })),
        downloaded: torrent.downloaded,
        uploaded: torrent.uploaded,
        ratio: ratio,
        numPeers: torrent.numPeers,
      };
    }),
  stats: t.procedure.output(BackendStatsSchema).query(({ ctx }) => {
    const { trackerServer, seeder } = ctx as { trackerServer: TrackerServer; seeder: SeederInstance };
    
    // Get tracker stats
    const torrentsObj: Record<string, SwarmStats> = trackerServer?.torrents || {};
    const trackerEntries = Object.entries(torrentsObj) as Array<[string, SwarmStats]>;
    
    // Get seeder stats
    const client = seeder?.client;
    const seederTorrents: SeedTorrent[] = client?.torrents || [];
    
    // Merge torrents by infoHash
    interface MergedTorrent {
      infoHash: string;
      name?: string;
      magnetURI?: string;
      complete: number;
      incomplete: number;
      downloaded?: number;
      uploaded?: number;
      ratio?: number;
      numPeers?: number;
    }
    const mergedTorrentsMap = new Map<string, MergedTorrent>();
    
    // Add tracker torrents with deduplicated peer counts
    for (const [infoHash, swarm] of trackerEntries) {
      // Deduplicate peers by peerId to get accurate complete/incomplete counts
      const peers = swarm?.peers?.cache || {};
      const uniquePeerIds = new Set<string>();
      let completeCount = 0;
      let incompleteCount = 0;
      
      for (const peerData of Object.values(peers)) {
        const peer = peerData?.value;
        if (peer?.peerId) {
          // Only count each peerId once
          if (!uniquePeerIds.has(peer.peerId)) {
            uniquePeerIds.add(peer.peerId);
            if (peer.complete) {
              completeCount++;
            } else {
              incompleteCount++;
            }
          }
        }
      }
      
      mergedTorrentsMap.set(infoHash, {
        infoHash,
        complete: completeCount,
        incomplete: incompleteCount,
        numPeers: uniquePeerIds.size, // Total unique peers
      });
    }
    
    // Merge seeder torrents
    for (const torrent of seederTorrents) {
      const existing = mergedTorrentsMap.get(torrent.infoHash);
      if (existing) {
        // Recalculate ratio based on actual uploaded/downloaded
        const ratio = torrent.downloaded > 0 ? torrent.uploaded / torrent.downloaded : 0;
        mergedTorrentsMap.set(torrent.infoHash, {
          ...existing,
          name: torrent.name,
          magnetURI: torrent.magnetURI,
          downloaded: torrent.downloaded,
          uploaded: torrent.uploaded,
          ratio: ratio,
          // Keep the deduplicated peer count from tracker
        });
      } else {
        const ratio = torrent.downloaded > 0 ? torrent.uploaded / torrent.downloaded : 0;
        mergedTorrentsMap.set(torrent.infoHash, {
          infoHash: torrent.infoHash,
          name: torrent.name,
          magnetURI: torrent.magnetURI,
          complete: 0,
          incomplete: 0,
          downloaded: torrent.downloaded,
          uploaded: torrent.uploaded,
          ratio: ratio,
          numPeers: 0,
        });
      }
    }
    
    return {
      torrentsCount: mergedTorrentsMap.size,
      torrents: Array.from(mergedTorrentsMap.values()),
    };
  }),
});

export type BackendRouter = typeof backendRouter;

export function createBackendStatsServer(
  trackerServer: TrackerServer,
  seeder: SeederInstance,
  port: number
) {
  return createHTTPServer({
    router: backendRouter,
    createContext: () => ({ trackerServer, seeder }),
  }).listen(port);
}
