# STORIES.md — SPDD-ready stories consolidated from the 2026-10-31 audit batch

Repo: `<data-dir>/home/kinhive` @ `6580bf6` (HEAD). Six prior tasks were completed: Cedar/AuthHook, concurrency, query/index, PR #128 review, ops runbook, and dependency plan. In this file, those outputs served **only as a topic index**. I re-checked every story below against HEAD, and the citations come from the repo. Paths are relative to the repo root. `BE` = `packages/backend/src`.

Format: each story fits the repo's REASONS canvas (`spdd/prompt/story-28-…md`: Requirements / Environment / Architecture / Operations / Norms / Safeguards). The fields below map to it as follows: **Goal** → Requirements, **Preconditions** → Environment/Current State, **Assertions** → Operations acceptance, **Files touched** → Architecture "File Changes".

Priority order: S1, S2, S3, S4, S5, S6, S7, S8, S9.

---

## S1 — Dependabot auto-merge must not bypass the test suite (CI, High)

**Evidence at HEAD**

- On `pull_request`, only `lint-and-format` runs (`.github/workflows/ci.yml:27,31`). `quality-and-unit` is skipped for PRs (`ci.yml:80`: `if: github.event_name != 'pull_request'`).
- Auto-approve adds the `automerge` label to every semver-minor/patch update (`.github/workflows/dependabot-auto-approve.yml:25-28,50`). Under semver, a minor bump of a 0.x crate or package is a breaking bump.
- Auto-merge fires when the `CI` workflow_run reports `success` (`dependabot-auto-merge.yml:3-8,16-18`) and squash-merges labelled PRs (`:44,55-59`). So a passing lint is enough to merge.
- `.github/dependabot.yml` groups all minor and patch updates together (`npm-patch-minor`, `cargo-patch-minor`) with no `ignore` rules for 0.x frameworks.

**Goal:** a Dependabot PR is auto-merged only after the backend and frontend build and unit tests pass. Updates to 0.x packages (iroh-*, ripple/@ripple-ts/@tsrx) are never auto-approved.

**Preconditions:** a branch-protection or required-check name is available for the new gate. `pnpm test:backend:fast` and `pnpm test:frontend:unit` exist in `package.json`.

**Assertions**

1. A Dependabot PR that bumps `iroh` 0.x→0.(x+1) gets no `automerge` label.
2. A Dependabot patch PR runs a compile and unit-test job, and auto-merge does not fire until that job succeeds.
3. A non-Dependabot PR still runs only the cheap gate, so the intent of `6580bf6` is preserved.
4. `ripple`, `@ripple-ts/*` and `@tsrx/*` land in one group PR.

**Files touched:** `.github/workflows/ci.yml`, `.github/workflows/dependabot-auto-approve.yml`, `.github/workflows/dependabot-auto-merge.yml`, `.github/dependabot.yml`.

---

## S2 — Make production deploys reproducible and rollback first-class (Ops, High)

**Evidence at HEAD:** `docker-compose.prod.yml:27` and `:51` use the `…-backend:latest` and `…-web:latest` images. Caddy, by contrast, is digest-pinned (`:82`). Nothing under `infra/roles` or `infra/playbooks` references an image tag variable or a rollback.

**Goal:** the operator deploys a specific `sha-<short>` tag and can roll back to the previous tag with one command. Every deploy takes a pre-deploy backup of `backend-data`.

**Preconditions:** CI publishes `sha-<short>` tags (the publish job is `ci.yml:361-366`).

**Assertions**

1. `docker-compose.prod.yml` resolves the image from an env var such as `BACKEND_IMAGE_TAG`, with a default.
2. The Ansible play writes the deployed tag and the previous tag on the host.
3. A rollback play redeploys the previous tag, and the post-deploy gates (`/api/nodeInfo` → 401) pass.
4. The deploy fails if the pre-deploy backup step fails.

**Files touched:** `docker-compose.prod.yml`, `infra/roles/*` (deploy role and env template), `infra/playbooks/*` (new rollback play), `infra/README.md`.

---

## S3 — ReadSyncManager: no overlapping sync loops; shutdown joins tasks (Concurrency, High)

**Evidence at HEAD**

- `BE/sync/progress.rs:146-156`: `start_or_replace` calls `handle.abort()` and immediately spawns the replacement. `abort()` is asynchronous: the old future keeps running until its next `.await`. An old loop and a new loop can therefore overlap on the same `doc_id`.
- `progress.rs:159-164` (`stop_all`) and `:169-176` (`stop_doc`) abort tasks but never await them.
- `BE/lib.rs:278-286`: `ServerHandles::close` aborts `auth_enforce`, `blob_auth` and `compaction` without awaiting them, then shuts down the router and endpoint while those tasks may still be running.

**Goal:** at most one sync task exists per document at any instant. Shutdown is complete once `close()` returns.

**Preconditions:** none. The change is internal to the backend.

**Assertions**

1. Test: call `start_or_replace` twice with a task that holds a shared counter across an `.await`. The counter never exceeds 1.
2. `stop_all` and `stop_doc` return only after the aborted `JoinHandle`s resolve. `JoinError::is_cancelled` is ignored.
3. `close()` awaits all aborted handles before `iroh_router.shutdown()`.
4. Existing `pnpm test:backend` stays green.

**Files touched:** `BE/sync/progress.rs`, `BE/lib.rs`, `BE/sync/README.md` (API notes at `:61-65`).

---

## S4 — WatcherManager: restart after a dead watcher (Concurrency, High)

**Evidence at HEAD:** `BE/fs/watcher.rs:482-485` checks `watchers.contains_key(&doc_id)` and returns `WatcherStartup::ready()`. It never checks whether that entry's tasks are still alive. If the ingest or debounce tasks exited (panic, error, notify failure), the stale entry turns every later `start_watcher` into a silent no-op. The `watchers` lock is also held across `tokio::fs::create_dir_all` and the notify setup (`:482-505`).

**Goal:** `start_watcher` replaces an entry whose tasks have finished. The lock is not held across filesystem I/O.

**Assertions**

1. Test: start a watcher, force its ingest task to end, then call `start_watcher` again. A new watcher starts, and file changes reach the doc.
2. While watcher setup for doc A is in progress, `is_watching(B)` (`:470`) does not block.
3. Two concurrent `start_watcher(A)` calls still produce exactly one watcher.

**Files touched:** `BE/fs/watcher.rs`, `BE/fs/README.md`.

---

## S5 — Bound the per-ticket claim-lock map (Concurrency, Low)

**Evidence at HEAD:** `BE/protocol/entitlement_claim.rs:103` declares `claim_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>`, and `:130-137` inserts one entry per ticket (`entry(..).or_default()`). No code ever removes an entry.

**Goal:** an entry is evicted once no claim holds it.

**Assertions:** after N distinct claims finish, `claim_locks.len()` is 0, or ≤ 1 per in-flight claim. Concurrent claims on the same ticket still serialize. The existing claim tests still pass.

**Files touched:** `BE/protocol/entitlement_claim.rs`.

---

## S6 — Prefix queries use index range scans, not `LIKE` (Performance, Medium)

**Evidence at HEAD**

- `BE/store/projection_cache.rs:1042`: `SELECT DISTINCT stream_id FROM events WHERE stream_id LIKE ?1`. SQLite only uses an index for `LIKE` under certain settings, so this query scans the whole `events` table. It is the entry point for ticket, invite and peer list projections.
- `projection_cache.rs:891`: `trust_state_cache WHERE stream_id LIKE ?1`.
- `BE/store/ticket_store.rs:206-208`: `LIKE 'ticket:ticket-%'`. This runs only at startup.

**Goal:** each query becomes `stream_id >= ?1 AND stream_id < ?2`, where the upper bound is the prefix with its last character incremented.

**Assertions**

1. `EXPLAIN QUERY PLAN` shows `SEARCH … USING … INDEX idx_events_stream_seq (stream_id>? AND stream_id<?)` for Q1, and a PK `SEARCH` for the trust query.
2. A unit test for `prefix_upper_bound("ticket:")` returns `"ticket;"`.
3. The behavior change is documented: matching is now case-sensitive and `_` is no longer a wildcard. All call-site prefixes are lowercase and contain no `_` wildcards, and a test confirms this.
4. `pnpm test:backend:migrations` and `pnpm test:backend` stay green.

**Files touched:** `BE/store/projection_cache.rs`, `BE/store/ticket_store.rs`.

---

## S7 — Index `joined_tickets(joined_at)` (Performance, Low)

**Evidence at HEAD:** `BE/store/ticket_store.rs:247` runs `FROM joined_tickets ORDER BY joined_at DESC`. The only index on that table is `idx_joined_tickets_share` on `share_id` (`BE/sql/migrations/0000_init.sql:18-19`), so SQLite sorts with a temp B-tree.

**Goal:** add migration `0002_…sql` with `CREATE INDEX IF NOT EXISTS idx_joined_tickets_joined_at ON joined_tickets(joined_at)`. Migrations are auto-discovered, and the existing files are `0000_init.sql` and `0001_trust_state_cache.sql`.

**Assertions:** the query plan for `GET /api/tickets/joined` shows no `USE TEMP B-TREE FOR ORDER BY`. The migration is idempotent on an existing DB.

**Files touched:** `BE/sql/migrations/0002_joined_tickets_joined_at.sql` (new).

---

## S8 — Remote entitlement claim enforces the ticket-level Cedar policy (Security, Medium)

**Evidence at HEAD**

- The local join path evaluates the **ticket** policy: `BE/handlers/join_pipeline.rs:111` (`if let Some(ref cedar_text) = record.cedar_policy`). It counts consumers via `projected_consumer_count` (`:113-117`).
- The remote claim path (`BE/protocol/entitlement_claim.rs:229-246`) evaluates only `ent.cedar_policy`. `grep` finds no read of the issued ticket's `cedar_policy` anywhere in that file. The code comment at `:229-231` says the remote path "enforces the same Cedar policy as the local join path", but the code does not match that claim.
- Both paths **fail open** when the policy is `None`: each is an `if let Some` with no `else` branch.

**Goal:** a remote claim is denied whenever the local join of the same ticket would be denied: expiry, use-count, and constraints updated after issue.

**Assertions**

1. Test: issue a ticket with `max_uses=1`, consume it locally, then make a remote claim on a fresh entitlement. The claim is denied with "policy denied".
2. Test: tighten the ticket constraints after issue. The remote claim follows the new constraints.
3. Decision recorded in the spec: when `cedar_policy` is `None`, the path either denies (fail-closed) or the absence is documented as "no constraints". Both paths behave the same either way.

**Files touched:** `BE/protocol/entitlement_claim.rs`, possibly `BE/ticket_policy*.rs`, `specs/authorization.md`, `specs/ticket-lifecycle.md`.

---

## S9 — Decide and document transport-level enforcement under `AuthMode::Open` (Security, decision story)

**Evidence at HEAD:** `BE/auth.rs:9-11` and `:65-73` make `AuthMode::Open` the default and accept every peer that completes the handshake. Access control is delegated to iroh-docs capabilities. The Strict-mode doc (`:13-18`) itself warns that the joiner's reverse sync is rejected unless both sides are pre-populated. In Open mode, revoking a peer therefore cannot close its transport connection.

**Goal:** an ADR or spec section states whether revocation must cut existing connections in Open mode. If it must, the hook drops connections of revoked node IDs (`connections` map, `auth.rs:60`).

**Assertions:** a spec entry exists in `specs/authorization.md`. If enforcement is chosen, a test shows that after revocation the peer's live connection to the managed ALPNs is closed within N seconds.

**Files touched:** `specs/authorization.md`, and possibly `BE/auth.rs`.

---

## Excluded / not converted

- **PR #128 review findings (P-CAP-20/21 wording, §7.5 tests):** these concern an unmerged docs PR, not HEAD (`git log` HEAD = `6580bf6`). They belong in PR comments, not stories.
- **Dependency upgrade sequence (rusqlite 0.41, utoipa 6, iroh set, ripple 0.6, TS 7):** these are follow-ups gated on S1. Each should become its own story once S1 lands.
- **Lower-ranked findings not re-verified this round:** Cedar string interpolation and schema looseness (Low); the read-sync/watcher revocation asymmetry (Info); N+1 batch loading in projections; `INSERT … RETURNING` on append.
- No code patch was produced: this task is consolidation only.
