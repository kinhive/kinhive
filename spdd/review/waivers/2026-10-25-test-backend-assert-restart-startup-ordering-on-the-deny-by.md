## 2026-10-25 — test(backend): assert restart startup ordering on the deny-by-default blob path (ARCH-015)

- Scope: packages/backend/src/lib.rs (startup comments), packages/backend/tests/joiner_restart.rs
- Why lightweight: Validation follow-up on the architecture-map-2026-10 findings. The startup-order invariants in the composition root were comment-only and one stated rationale was stale: the comment claimed iroh-docs keeps the sync flag of the first open, while the docs actor upgrades `state.sync |= opts.sync` on any later open. The comment is rewritten present-tense with the verified mechanism and the restart test now asserts the ordering on the deny-by-default blob path (rebuilt index entry + owner authorization + post-restart fetch of an already-shared file). Comment and test changes only, no behavior change.
- Risk check: cargo fmt/clippy --tests clean; joiner_restart and lib unit tests green. Multi-peer serving coverage stays a named gap (Story 70 harness / ARCH-010).
- Follow-up: none.
