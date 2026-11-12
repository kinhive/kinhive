## 2026-11-12 — fix(specs): give the stopped-share progress rule its own SYNC-014 ID

- Scope: `specs/sync-reconciliation.md` (§ "Sync Progress Reporting": `SYNC-012` → `SYNC-014`),
  `packages/backend/tests/memory_budget.rs` (the `/// Spec:` citation on
  `memory_budget_read_sync_progress_released_on_stop`).
- Why lightweight: a gate fix, not a behaviour change. #417 defined `SYNC-012` for the
  stopped-share progress rule while #411 had already used `SYNC-012` for the selective-sync
  statement, so `scripts/check-spec-ids.sh` reports the ID as defined twice and exits 1 on `main`
  (`6a9731b`); `scripts/check-spec-links.sh` inherits that failure. Renaming the later definition
  to the next free ID restores the gate without touching a word of either statement.
- Risk check: `bash scripts/check-spec-links.sh` exits 0 on the branch (`ID integrity clean`);
  the same script exits 1 on `origin/main` and 0 on `eba657b`, so the regression is #417's and
  this is its only cause. No code, no test body and no assertion changes — the diff is two lines.
- Follow-up: none. `SYNC-012` now means only the selective-sync statement; `SYNC-013` (provider
  demotion) and `SYNC-014` (progress release) are untouched.
