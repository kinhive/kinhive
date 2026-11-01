## 2026-11-01 — fix(sync): no overlapping read-sync loops; bound watcher shutdown

- Scope: `packages/backend/src/sync/progress.rs` (`ReadSyncManager::start_or_replace`, `stop_all`), `packages/backend/src/fs/watcher.rs` (`prune_finished`, `has_watcher`, `start_watcher`, `stop_all`).
- Why lightweight: lifecycle and ordering fix inside two managers. No event, projection, schema, API or policy change; the observable API surface is untouched.
- Risk check: `start_or_replace` now awaits the aborted predecessor inside the spawned replacement, so a replacement cannot write the same mirror while its predecessor is still unwinding; the lock is not held across that await. Both `stop_all` implementations release the mutex before awaiting, and cap the wait at 5s with a warning, so shutdown cannot hang on a wedged task. Full backend suite (clippy + nextest) runs on this branch.
- Follow-up: the audit's related proposals (per-ticket claim-lock map bounds, watcher restart policy) are separate changes and are not in this commit.
