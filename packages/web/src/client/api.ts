import { createTRPCClient, httpBatchLink } from '@trpc/client';
import type { BackendRouter } from '../../../backend/src/trpc.mts';

export const trpcClient = createTRPCClient<BackendRouter>({
  links: [httpBatchLink({ url: 'http://localhost:3000/trpc' })],
});

export type { BackendRouter };
