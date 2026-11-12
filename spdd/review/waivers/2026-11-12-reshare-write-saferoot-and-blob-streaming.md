## 2026-11-12 — fix(backend): enforce SafeRoot containment and stream blobs on reshare writes

- Scope: `packages/backend/src/services/reshare_service.rs`, `packages/backend/tests/reshare_write_forward.rs`, `specs/authorization.md`
- Why lightweight: targeted root-cause security and memory-bound bugfix in `apply_downstream_write` and `propagate_upstream_write` aligning downstream write-forward with existing `SafeRoot` (`DOC-KEY-006`/`DOC-KEY-007`) and `BlobSource` (`SYNC-010`) primitives
- Risk check: no new domain concepts, routes, or wire formats; reuses existing handle-bound `SafeRoot`, `NameMapIndex`, `BlobSource`, and `doc.set_hash`
- Follow-up: none — `specs/authorization.md` (`AUTH-035`) and integration tests updated in the same commit
