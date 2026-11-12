## 2026-11-12 — test(sync): name a hash no peer holds for the unfetchable-blob case

- Scope: `packages/backend/tests/mirror_cycle_fetch_failure.rs` (the orphan blob's `ingest_blob` → `Hash::new` plus `doc.set_hash`, and the comment that explains why the blob is unfetchable).
- Why lightweight: a test-fixture correction inside the story's own branch — the fixture's premise ("no registered provider ⇒ unfetchable") is exactly what SYNC-013's first-fetch fallback invalidates, so the file stopped exercising a fetch failure at all.
- Risk check: the test passes again in isolation (0.31 s) and the full suite is green at 656/656 with 18 skipped; no production code changes, so nothing else can move.
- Follow-up: none. The production change that invalidated the premise is covered by `packages/backend/tests/selective_sync.rs::a_missing_blob_demotes_one_hash_not_the_provider`.
