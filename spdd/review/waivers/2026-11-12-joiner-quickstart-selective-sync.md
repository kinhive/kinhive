## 2026-11-12 — docs(joiner): document selective sync in the joiner quickstart

- **Author:** autonomous-maintenance-agent
- **Scope:** `docs/12-joiner-quickstart.md`, `docs/12-joiner-quickstart.pl.md` (Story `#410`).
- **Why lightweight:** Documentation-only addition of the "Selective sync" / "Synchronizacja selektywna" section to the joiner quickstart and its Polish sibling, derived directly from the merged selective-sync implementation (`packages/backend/src/fs/ignore_patterns.rs`, `packages/backend/src/services/share_service.rs`, `packages/backend/src/reconciler/engine.rs`, `packages/backend/src/sync/disk_space.rs`, `packages/backend/src/sync/name_policy.rs`, and `packages/backend/src/handlers/shares.rs`).
- **Verification:** `pnpm format:check` and `pnpm check:spec-links`.
