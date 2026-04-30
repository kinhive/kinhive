# Fix E2E Test Port Collisions

## Context
- Peer 2 ports (web=3002, backend=46817) collide between `test_search_ui.spec.ts` and `docker-compose.yml`.
- Running local E2E and compose E2E simultaneously is impossible.
- Compose peer-1 ports (3000/46815) also collide with `dev:peer1` defaults.

| Context | Peer 1 Web | Peer 1 Backend | Peer 2 Web | Peer 2 Backend |
|---|---|---|---|---|
| dev:peer1/peer2 | 3000 | 46815 | 3002 | 46817 |
| test_search_ui.spec.ts | 3001 | 46816 | 3002 | 46817 |
| docker-compose.yml | 3000 | 46815 | 3002 | 46817 |

## Phase 1: Assign non-overlapping port ranges
- [ ] Choose distinct port ranges for each context (e.g., compose: 3010/3012, 46825/46827)
- [ ] Update `docker-compose.yml` port mappings
- [ ] Update `test_search_ui.compose.spec.ts` default URLs to match
- [ ] Update any docs referencing compose ports

## Phase 2: Additional fixes
- [ ] Add `test_search_ui.compose.spec.ts` to root `tsconfig.json` includes (currently missing — no IDE type-checking)
- [ ] Verify both E2E modes can run without port conflict

## Acceptance Criteria
- [ ] No port overlap between dev, local E2E, and compose E2E
- [ ] `pnpm test:e2e` passes
- [ ] `pnpm test:e2e:compose` passes (when compose stack is available)
- [ ] All compose spec files are included in tsconfig
