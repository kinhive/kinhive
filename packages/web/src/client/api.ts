import { createTRPCClient, httpBatchLink } from '@trpc/client';
import type { BackendRouter } from '../../../backend/src/trpc.mts';

export const trpcClient = createTRPCClient<BackendRouter>({
  links: [httpBatchLink({ url: '/trpc' })],
});

export type { BackendRouter };
