# Lightweight Waiver Archive: 2026-11

Archived: 2026-12-07

---

## 2026-11-01 — chore(spdd): store waiver entries as one file per commit

- Scope: `spdd/review/lightweight-waiver.md` split into `spdd/review/waivers/*.md` (one file per entry), `scripts/hooks/precommit-spdd-gate.sh` (waiver glob), `scripts/spdd-archive.sh` (reads and archives the entry directory), `spdd/template/lightweight-waiver-entry.md`, `docs/spdd-workflow-reference.md`, `AGENTS.md`, `.github/copilot-instructions.md`, `.gitattributes`.
- Why lightweight: tooling and docs only — no runtime code, no behavior change.
- Risk check: gate glob and archiver exercised locally (`check`, `waivers --days 0` twice for idempotence); entry bodies carried over byte-identical from the old log.
- Follow-up: the story-number allocator lands in the next commit.

## 2026-11-01 — docs(requirements): file five stories from the 2026-10-31 burndown audit

- Scope: `requirements/[User-story-115]` … `[User-story-119]` (new), `requirements/README.md` (regenerated), this waiver entry.
- Why lightweight: requirements-only card filing — no code, schema, spec or CI change; each card records an audit finding that already exists as a published analysis file.
- Risk check: every `file:line` anchor was re-read at the merge of #140 before the card was written; numbers claimed through `scripts/spdd-next-story.sh` (115-119, atomic ref reservation); `scripts/check-story-numbers.sh` clean; the four candidates already carried by open PRs (#144, #145) were deliberately not carded to avoid duplicate work items.
- Follow-up: cards 115 and 118 carry spec wording (AUTH-003 extension, transport-enforcement statement) that lands with their implementation, not with this PR.

## 2026-11-01 — docs(requirements): re-scope Story 54 onto `GetRequest::blob_ranges`

- Scope: `requirements/[User-story-54]chunk-level-parallel-downloads.md`.
- Why lightweight: documentation only — the story text is re-anchored on the mechanism that exists on master; nothing executable changes.
- Risk check: every claim was re-verified against `origin/master` instead of the old prose — `sync/multi_source_download.rs` (iroh-blobs `Downloader`, `RegistryDiscovery`, `SplitStrategy::None`, per-provider connect timeout with failover, `MAX_CONCURRENT_DOWNLOADS`), `sync/content_discovery.rs` (`can_sync_from` filter), `specs/sync-reconciliation.md` SYNC-002/SYNC-003/SYNC-005, `DownloadStatsTracker` (successes/failures/latency only, no byte counter) and iroh-blobs 0.103.1 (`GetRequest::blob_ranges`, `Remote::execute_get`, `BlobStatus::Partial { size }`).
- Follow-up: implementation remains Story 54 Phases 1-4 under full SPDD (Canvas first); SYNC-005 flips from "not met" to met only when chunked serving lands.

## 2026-11-01 — docs(spdd): record how generated dashboard conflicts resolve

- Scope: `docs/spdd-workflow-reference.md` (merge-conflict note for derived files).
- Why lightweight: documentation only.
- Risk check: the union driver behaviour was reproduced (two branches inserting dashboard rows rebase without a conflict; both rows survive and the generator normalises them).
- Follow-up: none.

## 2026-11-01 — feat(spdd): reserve user-story numbers atomically

- Scope: `scripts/spdd-next-story.sh` (new), `scripts/check-story-numbers.sh` (new), `package.json` (`check:story-numbers`), `docs/spdd-workflow-reference.md`, `AGENTS.md`.
- Why lightweight: tooling and docs only — no runtime code, no behavior change.
- Risk check: six parallel claims produced six distinct numbers against the live remote; claiming a taken number is rejected by the force-with-lease guard (verified "stale info"); the duplicate checker was proven against a fabricated duplicate (Story 101 on a throwaway branch) and passes clean on master plus open PRs.
- Follow-up: wire `check:story-numbers` into the periodic local CI substitute.

## 2026-11-01 — fix(sync): no overlapping read-sync loops; bound watcher shutdown

- Scope: `packages/backend/src/sync/progress.rs` (`ReadSyncManager::start_or_replace`, `stop_all`), `packages/backend/src/fs/watcher.rs` (`prune_finished`, `has_watcher`, `start_watcher`, `stop_all`).
- Why lightweight: lifecycle and ordering fix inside two managers. No event, projection, schema, API or policy change; the observable API surface is untouched.
- Risk check: `start_or_replace` now awaits the aborted predecessor inside the spawned replacement, so a replacement cannot write the same mirror while its predecessor is still unwinding; the lock is not held across that await. Both `stop_all` implementations release the mutex before awaiting, and cap the wait at 5s with a warning, so shutdown cannot hang on a wedged task. Full backend suite (clippy + nextest) runs on this branch.
- Follow-up: the audit's related proposals (per-ticket claim-lock map bounds, watcher restart policy) are separate changes and are not in this commit.

## 2026-11-01 — perf(store): seek stream-id prefixes instead of scanning with LIKE

- Scope: `packages/backend/src/store/projection_cache.rs` (`list_stream_ids`, `list_trust_grants_from`, new `prefix_upper_bound`), `packages/backend/src/store/ticket_store.rs` (`next_seq`), `packages/backend/src/sql/migrations/0002_joined_tickets_joined_at.sql` (new).
- Why lightweight: performance-only rewrite of three queries plus one index. Same rows, same order, same types; no API contract, event, projection or policy change. `LIKE 'prefix%'` is case-insensitive in SQLite by default and therefore cannot seek `idx_events_stream_seq`; a `>= prefix AND < upper_bound` range is BINARY, so it can.
- Risk check: all call sites pass lowercase ASCII prefixes that end in `:`, so the range bound is `;` — one byte above, below any real suffix. The existing suite exercises every touched path (`/api/tickets/issued`, `/api/tickets/joined`, `/api/invites/list`, `/api/sharePeers`, `/api/entitlements/*`, `next_seq`), and the full backend suite runs on this branch. No index is dropped: `idx_events_type` stays because `projection_cache.rs:121` still filters `event_type = 'AllSyncStopped'`.
- Follow-up: the N+1 shapes in the same report (one `list_stream_ids` call followed by a per-stream materialisation) are a separate change; this one only removes the index scan underneath them.

## 2026-11-01 — test(backend): serialize memory-budget tests on one measurement lock

- Scope: `packages/backend/tests/memory_budget.rs` (one shared measurement lock, acquired by every test).
- Why lightweight: test-harness isolation fix. No production code, event, schema, API or policy change.
- Risk check: the lock only orders the nine `#[ignore]`-d tests within their own binary, so a test's RSS growth cannot include a sibling's allocations; production paths and the nextest route (`pnpm test:backend:memory`, one process per test) are untouched. Measured on this branch with the CI command `cargo test --manifest-path packages/backend/Cargo.toml -- --ignored memory_budget`: 3 of 5 unlocked runs fail at 32.3-32.5 MB against the 32 MB budget, and 4 of 4 locked runs pass (including `--test-threads=9`).
- Follow-up: the CI step can switch to `pnpm test:backend:memory` once the App holds `workflows: write` or the owner edits `.github/workflows/ci.yml`; the lock keeps the current step honest either way.

## 2026-11-02 — Install pnpm from npm in the web image (Node 26 ships no corepack)

- Scope: packages/web/Dockerfile
- Why lightweight: Node stopped bundling corepack in v25, so `RUN corepack enable` failed with `corepack: not found` (exit 127) and broke `Docker Build And Compose E2E` on main. Both stages now install pnpm from npm at the version `package.json#packageManager` pins, read inside the image so the pin stays single-sourced. Dockerfile-only, no application logic or behaviour change.
- Risk check: the version lookup was exercised on Node 26 — `npm install -g pnpm@10.33.0` succeeds and `pnpm --version` reports 10.33.0. The image build itself is covered by `Docker Build And Compose E2E`, which skips on pull_request, so the post-merge dispatch run is the end-to-end proof.
- Follow-up: none. When the pnpm pin moves to 12 (Story #238) the Dockerfile needs no edit; it follows `packageManager`.

## 2026-11-03 — fix(protocol): reclaim per-ticket claim locks once claims settle

- Scope: `packages/backend/src/protocol/claim_locks.rs` (new `ClaimLocks` registry), `packages/backend/src/protocol/entitlement_claim.rs` (the `claim_locks` field and the `live_claim_locks` accessor), `packages/backend/tests/claim_security.rs` (reclamation regression test), `specs/authorization.md` (AUTH-005 bounded-registry clause).
- Why lightweight: the claim protocol keeps its behavior — wire format, policy evaluation and emitted events are untouched; only the lifetime of the per-ticket serialization lock changes. No schema, API or domain change.
- Risk check: the registry holds a `Weak` reference per ticket and the claim task keeps the strong `Arc` for its critical section, so a waiter upgrades to the lock the holder already owns (a unit test asserts the handle identity) and a fresh lock is created only after the previous one is gone — no window with two mutexes on one ticket. The registry mutex is a `std::sync::Mutex` held for map operations only, never across an `await`, so it cannot trip `clippy::await_holding_lock` or stall the claim path. Gates: `pnpm test:backend` (nextest, includes the library unit tests) and the `claim_security` integration binary.
- Follow-up: none.

## 2026-11-03 — ci(workflow): cancel the sibling heavy suite when either leg fails (Story 258, #258)

- Scope: `.github/workflows/ci.yml` — `integration-and-e2e` and `docker-build-and-compose-e2e` fold into one `heavy-suite` matrix job (`strategy.fail-fast: true`) whose legs report as `heavy-suite (integration)` / `heavy-suite (docker)`; every step survives behind an `if: matrix.suite == '…'` guard, including both disk-budget steps and their `df -h` prints, and `docker-image-publish` now needs `heavy-suite`. One line of `docs/10-deployment.md` follows the merged job's name. No product code, tests, specs or generated files change.
- Why lightweight: the diff is workflow orchestration only — no runtime behavior, API surface or persisted state. Per-suite steps, runner image, timeouts and the publish trigger are unchanged; the single new behavior is that a failing leg cancels its sibling, which the matrix strategy provides natively.
- Risk check: `fail-fast` cancels only inside `heavy-suite`, so the run still concludes `failure` (a failed leg fails the job) and the failing leg's log stays intact. Option 1 from the story — an `if: failure()` step calling the run-cancel API — was rejected because GitHub has no per-job cancel endpoint: cancelling the run flips its conclusion to `cancelled`, which both contradicts the acceptance criterion and silently disables the `workflow_run == 'failure'` routing that wakes the CI watchdog on a red master run. The job names change, which would break required status checks — `main` carries none (`branches/main` reports `protected: false`, `required_status_checks.enforcement_level: "off"`), so nothing gates on them. A per-leg `name:` expression was dropped after measuring that GitHub records the unrendered expression as the check name on skipped (pull-request) plans. Step guards are the review hazard of the matrix shape, so the legs are split by section comments and the guard text is uniform; a green run executes exactly the steps its previous job executed.
- Follow-up: prove the cancellation on a real red master batch (approval for the ~30-40 min dispatch is the open question on the story card) and record the measured saving.

## 2026-11-03 — docs(ci): report the current state of every CI performance lever

- Scope: `docs/09-ci-performance-analysis.md` (rewritten as a present-tense status report for the ten levers tracked by Story 40) and this waiver entry.
- Why lightweight: docs-only correction. The reference document is restated against the default branch's configuration files; no application source, test, workflow or runtime behaviour changes.
- Risk check: every claim is checked against `origin/main` (`.cargo/config.toml`, root `Cargo.toml`, `.config/nextest.toml`, `.github/workflows/ci.yml`, `packages/backend/Dockerfile`, `.vscode/settings.json`, devcontainer files) and carries a `file:line` reference; the unsourced timing tables are dropped rather than restated.
- Follow-up: items 5, 6, 8 and 10 stay deferred and wait for an owner decision on #161.

## 2026-11-03 — ci(dependabot): merge only behind a compile-and-unit-test gate (Story 116, #229)

- Scope: `.github/workflows/ci.yml` (new `Dependabot Gate` job: backend library tests, web build with its type-check, web unit tests), `.github/workflows/dependabot-auto-merge.yml` (rewritten: gate check by name, policy verdict, visible refusals and failures), `.github/workflows/dependabot-auto-approve.yml` (removed — its approve/label decision moved into the merge workflow's write-permission context), `.github/dependabot.yml` (comment only), `scripts/dependabot-merge-policy.mjs` with `scripts/tests/dependabot-merge-policy.test.mjs`.
- Why lightweight: no application code, API contract or spec changes. Every edit is CI automation, and the human-pull-request gate (`Lint And Format` only) is untouched, so the PR-cost intent of `6580bf6` survives.
- Risk check: policy logic covered by 13 `node --test` cases (0.x minor refused, ≥1.0 minor allowed, major refused, downgrades refused, unreadable versions refused, grouped PR refused when any member is refused, PR-number mismatch refused); the CLI was run with `$GITHUB_OUTPUT`/`$GITHUB_STEP_SUMMARY` set and with a missing metadata file. All four workflows parse under `actionlint` 1.7.7 and `prettier --check`. The check-run lookup was verified against the live API (job check runs sit on the pull-request head SHA inside `workflow_run.check_suite_id`). Nothing can exercise the new job until a real Dependabot PR appears, which the private repo blocks — that verification stays open.
- Follow-up: the workflows stay `disabled_manually` until the repository is public; the existing weekly watcher re-enables them.

## 2026-11-03 — feat(deploy): deploy a named image tag and roll it back in one command

- Scope: `scripts/release-state.sh` (release record helper: tag → digest resolution, deploy/rollback plan, pre-deploy volume archive), `scripts/release.sh` (operator wrapper for the plays), `infra/roles/kinhive` (release plan, backup block, `.env` pins, record write, registry derived from the pins, gate `--only` passthrough), `infra/playbooks/{deploy,rollback,release-status}.yml`, `infra/tests/` (local smoke test), `docs/10-deployment.md`, `infra/README.md`, `docker-compose.prod.yml` (comment only).
- Why lightweight: deployment tooling, docs and scripts; no application code, HTTP contract, event or schema change.
- Risk check: the release flow was exercised end-to-end on this machine against a throwaway registry and two fixture releases — first deploy (record with no previous), repeated deploy of the same tag (`changed=0`, no backup), second tag (previous recorded, volume archived), rollback (previous replayed, record rotated), a failing backup (play aborts with the containers untouched and the backend back up), and a pinned deploy (compose pins, `"tag": null`). 32 assertions, run from `infra/tests/release-local.sh`.
- Follow-up: the real hosts still run the pre-#204 layout until the next deploy, so their first tagged deploy records `"previous": null` (or the measured digests); the record only starts with the first Ansible-managed deploy after this lands.

## 2026-11-03 — fix(deploy): pin image digests and keep the node state on the named data volume

- Scope: `packages/backend/Dockerfile` (drops the image-declared `VOLUME /data/iroh`), `docker-compose.prod.yml` (digest pins as the defaults of `KINHIVE_BACKEND_IMAGE` / `KINHIVE_WEB_IMAGE`; the data volume is mounted at `/data/iroh`), `scripts/deploy-gate.sh` (live gate: images, binary, data, relay, connectionPath), `scripts/check-image-pins.sh` + `package.json` (`check:image-pins`, wired into `test:ci`), `infra/roles/kinhive` (installs the gate, runs it at the end of a deploy, one-time `data-volume.yml` migration), `docs/10-deployment.md`, `infra/README.md`.
- Why lightweight: deployment configuration, docs and two read-only measure scripts; no application code, HTTP contract, event or schema change.
- Risk check: the shadowing mechanism and its fix were reproduced with local Docker — an image declaring `VOLUME ["/data/iroh"]` gets an anonymous volume at that path when a named volume is mounted at `/data`, and gets none when the mount covers `/data/iroh` exactly (both layouts measured; the gate's `data` check fails the first and passes the second). The migration task was exercised on its three branches (migrate, both volumes populated, no named volume to move to) and once end-to-end onto a migrated tree. Read-only measurement of both deployment hosts: `images` FAIL (pin is a `:latest` tag), `data` FAIL (anonymous volume at `/data/iroh`), `relay` PASS (production n0 relay, zero `iroh-canary` lines since the container started), `connectionpath` PASS (one peer, `direct`). No deploy was run from this branch.
- Follow-up: move both pins to `ghcr.io/kinhive/kinhive-*` once a master publish has produced them; the first real deploy needs `kinhive_dir` in the private inventory set to the directory the hosts were deployed from (they predate the current default) so the migration targets the existing compose project.

## 2026-11-03 — build(deps): drop the pnpm overrides for patched transitive dependencies (Story 61, #176)

- Scope: `pnpm-workspace.yaml` (the `overrides` block removed) and `pnpm-lock.yaml`, one commit per override.
- Why lightweight: manifest and lockfile cleanup only. No source, API, schema, or behaviour change — the dependency graph keeps the same packages and moves three of them forward on patch releases.
- Risk check: every override was re-measured before removal rather than assumed. A fresh resolution of the same manifests without the six `overrides` entries (pnpm 12.16.1, `pnpm install --lockfile-only`) yields devalue 5.9.4, browserslist 4.29.5, ws 8.22.1, source-map-js 1.2.2, baseline-browser-mapping 2.11.34 and fast-uri 3.1.9 — each at or above the range its override forced, so no override is load-bearing any more. The resulting lockfile is byte-identical to that single-shot probe and a full `pnpm install` on it leaves it unchanged. `pnpm audit` reports no advisory for any of the six at every step; the only remaining findings are minimatch (moderate, via the eslint chain) and zod (high, via bash-language-server), both out of scope here and unchanged by this work. Web unit tests (230) and integration tests (28) pass, and `prettier --check .` is clean. `pnpm build:web` cannot run in this container: turbo fails to spawn its child process (`Exec format error (os error 8)`), and it does so identically on the untouched base branch and on `main` with pnpm 10, so it is an environment condition, not a consequence of this change; the task's own command, `pnpm --filter @kinhive/web build` (`tsrx-tsc --noEmit` + `vite build`), runs green and emits the bundle.
- Follow-up: the minimatch override that once existed is unrelated (Story 22) and absent; no doc names the removed overrides as current state.

## 2026-11-03 — feat(scripts): run the three-peer scenarios against real backend processes (Story 70, #185)

- Scope: `scripts/e2e-peers.sh` (new), `docs/07-testing-strategy.md` (Tier 5 section).
- Why lightweight: developer/test tooling only — no product behaviour, API surface, schema, config default or CI workflow change. The in-process scenarios it exercises already ship on `main`.
- Risk check: the harness starts N backend binaries on ports it probes, drives them only through the authenticated HTTP API, and proves its own teardown (processes, `/proc/<pid>/environ` marker scan, run root removal). Exercised end to end: `run all` → transitivity PASS (11 checks), swarm PASS (15 checks) including a 1 MiB share-path download and a two-provider registry assertion, teardown 3/3 exited with 0 stray and the run root removed, ~9 s; `up`/`status`/`down`, `--peers 2|4`, `--keep` and a SIGTERM mid-run (no leftovers) also verified.
- Follow-up: Migration Plan step 6 (spec updates for the observed transitivity and swarm rules) remains a separate card; the corrupt-provider, untrusted-provider and conflicting-write acceptance criteria stay deferred with their named dependencies (Stories 54, 57, 79).

## 2026-11-03 — fix(entitlements): cascade a per-entitlement revoke to the grant it established

- Scope: `packages/backend/src/handlers/entitlements.rs` (revoke emits `GrantRevoked`, `ReadSyncStopped`, `WhitelistRevoked` and stops sync / disconnects the peer, as `/api/tickets/revoke` does), `packages/backend/tests/api_grants.rs` (two regression tests), `specs/ticket-lifecycle.md` (§ Entitlement Revocation).
- Why lightweight: the fix reuses existing events and the cascade already used by ticket revoke and the expiry sweep; no new event, schema, or API shape.
- Risk check: whitelist removal only when the peer holds no other grant; read sync stops only when no other grantee holds the share, so sibling entitlements keep their grants and sync (asserted by `entitlement_revoke_leaves_sibling_grants_untouched`). Both new tests fail without the handler change. Gates: fmt, clippy `--tests -D warnings`, nextest 503 passed / 10 skipped, `pnpm check:spec-links`.
- Follow-up: none.

## 2026-11-03 — chore(backend): rename the crate and binary to kinhive-backend

- Scope: `packages/backend/Cargo.toml` and `Cargo.lock` (package name), every `backend_rs` path in `packages/backend/src` and `packages/backend/tests`, the `RUST_LOG` default filter, the binary path in root `package.json` (`dev:backend`), `packages/backend/Dockerfile`, `scripts/hot-patch.sh`, `scripts/deploy-gate.sh`, `tests/e2e/test_backend_e2e.test.mts`, `tests/e2e/test_search_ui.spec.ts`, `README.md`, `README.pl.md`, `docs/07-testing-strategy.md`, `docs/10-deployment.md`, `packages/backend/README.md`, and the regenerated OpenAPI artifacts.
- Why lightweight: a pure identifier rename. No behavior, API shape, event, projection, schema or Cedar policy change; the generated OpenAPI differs only in its `info.title`, and the versioned wire/data identity surface is out of scope (tracked by #240).
- Risk check: the crate keeps its lib/bin split, so `kinhive-backend` builds the `kinhive_backend` lib and the `kinhive-backend` binary; `health-probe` and `export-openapi` bins are untouched. Containers started from an image published before the rename still run `/usr/local/bin/backend-rs`, so `hot-patch.sh` copies over the path the container's `CMD` names (falling back to probing both known paths) and `deploy-gate.sh` resolves the binary per container and per pinned image. `cargo build`, `fmt`, `clippy --tests -D warnings`, `pnpm test:backend` and `pnpm build:web` run on this branch.
- Follow-up: none in-repo; the remaining identity items are the wire/data surface (#240).

## 2026-11-03 — feat(mounts): report whether a mount is a directory (Story 253, #253)

- Scope: `packages/backend/src/fs/validation.rs` (`MountDescriptor::is_directory`), `packages/backend/src/api_types.rs` (`MountInfoResponse.isDirectory`), `packages/backend/src/handlers/meta.rs` (derive the flag per entry), `packages/backend/tests/api_shares.rs`, `packages/web/src/client/utils/mountUtils.mts` (`isDirectoryMount` reads the flag), the mount fixtures in the web unit tests and the two e2e specs, `specs/api-surface.md` (§ Mount Listing), `specs/web-infrastructure.md` (§ Mount Utilities), `specs/ui-components.md` (§ Mount Quick Select) and the generated OpenAPI pair plus `openapi.zod.mts`.
- Why lightweight: one derived field on an existing listing payload — no new route, schema object, policy or storage. The derivation is a `std::fs::metadata` check on a target the endpoint already returns, and the client change deletes a path-shape heuristic instead of adding logic.
- Risk check: a target that cannot be inspected reports `false`, which keeps it out of the folder pickers — the same outcome the removed deny lists produced for system-file bind mounts. The field is additive: consumers that ignore it keep working, and the regenerated OpenAPI artifacts fail type-check and zod validation if the backend and web drift apart.
- Follow-up: none — the mounts list's sorting and filtering rules are unchanged.

## 2026-11-03 — Migrate the pnpm pin from 10.33.0 to 12.16.1

- Scope: `package.json`, `packages/web/package.json`, `pnpm-workspace.yaml`, `.npmrc` (deleted), `pnpm-lock.yaml`, `.devcontainer/Dockerfile`, `scripts/check-image-pins.sh`, `README.md`, `README.pl.md`, `AGENTS.md`
- Why lightweight: toolchain and manifest migration only, no application code. pnpm 11 moved project settings out of `package.json#pnpm` and `.npmrc` into `pnpm-workspace.yaml` (one `allowBuilds` map replaces both `onlyBuiltDependencies` lists) and pnpm 12 keeps that layout. The official codemod performed the move; `lefthook` was restored to the build allowlist by hand, because the codemod merged the two lists without it and the pre-commit hook install would have stopped running silently. `scripts/check-image-pins.sh` now fails when the devcontainer's `PNPM_VERSION` default and `packageManager` drift apart.
- Risk check: measured on this checkout with pnpm 12.16.1 — `pnpm install` twice leaves the lockfile byte-identical; `pnpm lint`, `pnpm format:check`, `pnpm test:ci` (image pins, OpenAPI drift, spec links, 230 web unit, 28 integration, 14 Playwright e2e), `cargo fmt --check`, clippy `--tests -D warnings` and 512 backend tests all pass; the web image builds and reports pnpm 12.16.1. The lockfile diff is additive only: 15 boot-document entries (`pnpm@12.16.1` and its `@pnpm/exe.*` platform binaries) and no dependency version moves.
- Follow-up: none.

## 2026-11-03 — feat(shares): purge a share end-to-end (Story 86, #200)

- Scope: `packages/backend/src/services/share_service.rs` (`remove_share` gains `purge`, `purge_share_state`, `remove_materialized_files`), `handlers/shares.rs` and `api_types.rs` (`ShareRemoveInput.purge`), `handlers/join_pipeline.rs` (redeem refuses a removed namespace), `store/mirror_state.rs` and `store/ticket_store.rs` (row deletion), `packages/backend/tests/api_share_purge.rs`, `specs/space-identity.md` (§ Space Purge, SPACE-005..008), the generated OpenAPI pair, and the web `ShareDetails` purge confirmation with en/pl strings.
- Why lightweight: the change is an opt-in flag on the existing `POST /api/shareRemove`; `purge` defaults to `false`, so the existing removal cascade, its restart contract (SPACE-004) and its tests are unchanged. Semantics are specified in `specs/space-identity.md` before the code.
- Risk check: purge is destructive, so the joiner file deletion removes only paths recorded in `mirror_entries` (relative, normal components only) and leaves user-owned files beside the mirror; an owner purge never touches its source directory. Retried purges are idempotent because the removal marker is written before any deletion. Blob bytes are not unlinked: iroh-blobs deletes only through garbage collection, which the backend does not run (documented in the spec).
- Follow-up: owner-to-joiner purge propagation is deliberately out of scope (SPACE-007); enabling blob GC to reclaim disk is a separate decision.

## 2026-11-03 — feat(sync): serve a read-only source root in publishing-only mode (Story 76, #191)

- Scope: `packages/backend/src/fs/validation.rs` (`is_writable_root`, a read-only mount accepted for `RootPathPurpose::ShareSource`), `fs/watcher.rs` (an existing root is never passed to `create_dir_all`), `services/share_service.rs` (publishing-only branch in `start_bidirectional_sync`, the same guard in `sync_read_mirror_once`, a `409` guard in `resolve_conflict`), `packages/backend/tests/read_only_source.rs` with `tests/fixtures/write_probe.c`, `specs/watcher-behavior.md` (§ Read-Only Source Roots, WATCH-008/009) and `docs/11-synology-deployment.md`.
- Why lightweight: no new endpoint, request field or wire type. Every change is a capability check on existing paths — the share, join, removal and restart flows keep their current shape, and a writable root behaves exactly as before, so existing tests that assert bidirectional behaviour are untouched. The guarantee and its acceptance are written into `specs/watcher-behavior.md` before the code, and the test binds to the IDs (WATCH-008/009).
- Risk check: the guarantee is the absence of write attempts, so it is asserted at the syscall boundary (an `LD_PRELOAD` probe over the whole lifecycle process) rather than by "no error was raised"; the same log must show the scan's read opens and the joining peer's writes, so a dead probe fails the test instead of passing it. `is_writable_root` answers for the nearest existing ancestor, which keeps a not-yet-created download target writable. Conflict resolution refuses with `409` before touching the filesystem. The probe needs a C compiler at test time (CI runners and the dev container have one).
- Follow-up: the Synology hardware run (deployment, reachability, external auth) stays with the owner — this change deliberately claims only the criteria verifiable without the NAS.
- Naming (2026-11-03): the guide's product references, `/volume1/docker/kinhive` paths and DSM project name follow the packaging rename (`kinhive`, Story 35/#160) instead of carrying `kinhive` into a new document.

## 2026-11-03 — chore(devcontainer): remove LEANN and the devcontainer tooling it dragged in

- Scope: `.devcontainer/Dockerfile`, `.devcontainer/devcontainer.json`, `.devcontainer/post-create.sh`, `.devcontainer/fix-volume-ownership.sh`, `.devcontainer/leann-mcp-wrapper.py` (deleted), `scripts/leann-rebuild.sh` (deleted), `opencode.jsonc`, `.gitignore`, `package.json`
- Why lightweight: deletion only. The semantic-search index installed for Story 58 never became an agent retrieval path, so the local MCP server, its wrapper, the uv install that carried it, the three volumes behind it and the rebuild script all go. Nothing under `packages/**` is touched and no runtime behaviour changes.
- Risk check: `git grep -i leann` no longer matches any live path — outside `spdd/archive/` only waiver records name the tool (one dated 2026-10-28 entry and this entry); no `uv` install or `UV_*` wiring is left under `.devcontainer/**`; `devcontainer.json` and `opencode.jsonc` parse as JSONC; `bash -n` passes on both edited shell scripts; `pnpm lint`, `pnpm format:check`, `pnpm build`, `pnpm check:image-pins` and a standalone `.devcontainer/Dockerfile` build stay green.
- Follow-up: the three named volumes (`kinhive-uv-tools`, `kinhive-hf-cache`, `kinhive-leann-registry`) still exist on hosts that already built the container; removing them is a `docker volume rm` on the owner's machine after the next rebuild.

## 2026-11-03 — docs: repoint retired requirements/ citations at the living specs

- Scope: `packages/backend/tests/multi_source_download.rs`, `packages/backend/tests/multi_peer_download.rs`, `packages/backend/tests/common/test_download_cluster.rs`, `packages/web/src/client/i18n/en.mts`
- Why lightweight: comment-only rewrite. Since the file-based backlog retired, `Spec:` annotations cited `requirements/[User-story-…]` paths that no longer exist, so each citation now names the living section (`specs/sync-reconciliation.md` § "Multi-Source Download" for the two download suites, `.github/instructions/web.instructions.md` § UI Terminology for the i18n dictionary). No story or archived-card path is cited: a story is not a durable reference and can be superseded, so the living spec is the only target. No executable statement, test assertion or behaviour changes.
- Risk check: the diff touches doc comments plus one TypeScript comment; nothing is compiled differently, which the gate confirms — `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `cargo nextest`, `pnpm build:web` and `pnpm check:spec-links` all pass on the branch.
- Follow-up: none. The spec already carries the story lineage in its `<!-- Informed by: [User-story-18], …, [User-story-55] -->` line, so no `specs/` edit is needed.

## 2026-11-03 — fix(auth): gate a remote claim on the issued ticket's policy

- Scope: `packages/backend/src/domain/ticket_policy.rs` (`evaluate_ticket_claim`), `packages/backend/src/store/projection_cache.rs` (`projected_consumer_bindings`), `packages/backend/src/handlers/join_pipeline.rs` (local join gate), `packages/backend/src/protocol/entitlement_claim.rs` (remote claim gate), `packages/backend/tests/claim_security.rs` and `packages/backend/tests/join_pipeline_tests.rs` (regression tests, fixtures that now carry the policy real issuance always writes), `specs/authorization.md` (AUTH-019).
- Why lightweight: root-cause defect fix. The remote entitlement-claim ALPN evaluated only the entitlement's policy, so a ticket consumed by a join could still be claimed remotely through a freshly minted entitlement, and constraints tightened after issue reached the local path and not the remote one. The card (Story 115) pre-decides the design — reuse `TicketPolicyEngine`, read the projected consumer count under the existing per-ticket claim lock — and the only open choice (the absent-policy rule) is settled by AUTH-019 in the same commit, so there is no analysis to author.
- Risk check: both entry points now call one engine method, so the rule cannot drift between them; the values fed to it (projected consumer bindings, `useCount = 0` for an already-bound consumer) are the local path's own inputs. The change is fail-closed in two places that were silently permissive: an absent ticket policy denies, and a failed consumer-count lookup denies instead of falling back to a stale `use_count`. Re-claims stay idempotent (`reclaim_by_the_bound_node_stays_idempotent`), the claim lock is untouched, and no event, wire field, schema or API shape changes. Gates: `cargo fmt --check`, `clippy --tests -- -D warnings`, `pnpm test:backend` (nextest, full suite), `pnpm check:spec-links`, `pnpm build:web`.
- Follow-up: none.

## 2026-11-04 — fix(announce): scope content announcements to the announced Space

- Scope: `packages/backend/src/domain/trust_reducer.rs` (`can_announce_to_space`, `has_space_grant`, the announcement exception on `effective_caps`), `packages/backend/src/protocol/content_announce.rs` (`eligible_announce_targets`, `holds_space_grant`, the receiving-side gate in `ContentAnnounceHandler`), `packages/backend/src/store/projection_cache.rs` (`list_trust_grants_to`), `packages/backend/src/lib.rs` and `packages/backend/tests/common/test_download_cluster.rs` (handler wiring), `packages/backend/tests/multi_source_download.rs` (`wildcard_announce_never_reaches_non_member`), `packages/backend/tests/multi_peer_download.rs` (`announcement_for_unjoined_space_is_ignored`, `wildcard_grant_does_not_admit_foreign_announcements`), `specs/sync-reconciliation.md` (FETCH-003), `specs/authorization.md` (§ "Wildcard Trust").
- Why lightweight: hardening fix for a latent trust-scoping defect, not a feature. Announcements were selected and accepted through the wildcard-inclusive capability view, so a `"*"` grant would have admitted a peer to every Space's announcements. The policy outcome for every shipped flow is unchanged — no product path creates a `"*"` grant — and the change moves which grant a lookup reads. No new protocol surface, API, schema, event or wire variant.
- Risk check: both halves fail closed. The sender no longer advertises `(space, hashes)` to a peer whose only announce capability is a wildcard grant, and the receiver drops an announcement for a Space it holds no grant in (either direction) instead of registering the sender as a provider; a trust-store error drops the announcement rather than registering it. Cost on the receive path is two trust-cache reads per announcement — a prefix range over `trust_state_cache` for the outgoing direction and a suffix match for the inbound one — against none before, on a table that holds one row per (granter, grantee) stream; announcements are batched per Space and the registry is rebuilt from projected grants every sync cycle. The positive path is asserted in the same tests: a peer holding the grant for the announced Space still receives it, and the receiver still registers it.
- Gates: `cargo fmt --all --check`; `cargo clippy --tests -- -D warnings`; `cargo nextest run --lib --test multi_source_download --test multi_peer_download` (213/213); full `pnpm test:backend` (535 passed, 10 skipped); `pnpm check:spec-links`; `prettier --check` on both amended specs.
- Follow-up: F1 (cross-namespace metadata disclosure) stays a separate defect; `Serve` as an explicit opt-in (P-CAP-14) belongs to the manifest-protocol work.

## 2026-11-04 — fix(blob-auth): deny requests that address collection children

- Scope: `packages/backend/src/blob_auth.rs` (`get_selects_root_blob`, `get_many_selects_batch`, the `GetRequestReceived` and `GetManyRequestReceived` arms), `packages/backend/tests/blob_auth_security.rs` (`get_with_child_offsets_is_denied`), `specs/authorization.md` (AUTH-020).
- Why lightweight: hardening fix for a latent hole, not a feature. Story 291 names the defect, the mechanism (iroh-blobs serves the range at offset >= 1 as the child of a `HashSeq` root without a second authorization check) and the design direction (`range_spec::is_blob()` is already public), so there is no analysis to author: the hash checks stay untouched and one request-shape predicate is added in front of each of them. No new protocol surface, no API, schema or event change.
- Risk check: the guard is fail-closed and narrow. `get` keeps accepting exactly the shape the whole-blob client emits (`GetRequest::blob`) and refuses every selection that can reach a child, including `GetRequest::all`. `get_many` ranges are index-aligned with the batch hashes, not children, so the batch predicate refuses only selections outside the batch or a sequence that repeats past it — a standard multi-hash batch built by `GetManyRequest::from_iter` still passes. The raw-blob paths were re-run against the real wire: `blob_auth_security` (10/10, including the new test and the existing deny-by-default wire test), `multi_source_download`, `multi_peer_download`, `three_peer_swarm`. The new test was also proven to fail with the guard disabled. Gates: `cargo fmt --check`, `clippy --tests -- -D warnings`, `cargo nextest` (the four binaries above plus the crate unit tests), `pnpm check:spec-links`.
- Follow-up: none. Collections stay unsupported; authorizing each child separately would be a deliberate relaxation with its own IDs.

## 2026-11-04 — fix(blob-auth): equal work on both denial paths

- Scope: `packages/backend/src/blob_auth.rs` (`authorize_blob_access`, new `authorize_blob_batch`, the `GetManyRequestReceived` arm), `packages/backend/src/store/ticket_store.rs` (grant projection meter), `packages/backend/src/store/projection_cache.rs` (meter increment), `packages/backend/tests/blob_auth_security.rs` (`deny_paths_do_equal_work`, `get_many_examines_every_hash_before_denying`), `specs/authorization.md` (AUTH-021).
- Why lightweight: hardening fix for an information leak, not a feature. Story 292 names the defect, the two branches that differ in work and the design direction (one lookup each on the allowed path, every hash examined before a batch is answered), so there is no analysis to author: the policy outcome of every path is unchanged and the ordering inside the decision is what moves. No new protocol surface, no API, schema, event or wire-variant change.
- Risk check: the change is fail-closed in both directions. `DenyUnknownHash` now projects grants before returning, so a broken store turns a previously unknown-hash denial into `DenyStoreError` — a denied request either way, logged with its reason. A refused `get_many` batch now costs one grant projection per hash instead of one per request up to the first refusal; an allowed batch already paid that. The allowed path keeps one share-index read and one grant projection, so the swarm's cost is unchanged. Measured: `deny_paths_do_equal_work` (unknown hash 0 grant projections vs 1 for an ungranted hash before the fix; 1 vs 1 after, wall clock inside a 2x band) and `get_many_examines_every_hash_before_denying` (1 vs 3 projections for a three-hash batch with the refusal first before the fix; 3 vs 3 after). Both tests were re-run against the pre-fix shapes to prove they fail there.
- Gates: `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `cargo nextest` (`blob_auth_security` 11/11, `--lib` unit tests, full `pnpm test:backend`), `pnpm check:spec-links`, `pnpm build:web`.
- Follow-up: constant-time behaviour across the network is out of scope (scheduling and transport dominate); the cross-namespace metadata disclosure tracked as F1 is a separate defect.

## 2026-11-04 — chore(identity): retire the last kinhive names from the wire and data contracts

- Scope: `packages/backend/src/protocol/{content_announce,entitlement_claim,trust_announce}.rs` (ALPN ids), `packages/backend/src/domain/ticket_policy.rs` and `packages/backend/cedar/schema.cedarschema.json` (Cedar namespace), `packages/backend/src/domain/space_invite.rs` (invite prefix), `packages/backend/src/fs/ignore_patterns.rs` (ignore file name), `packages/backend/src/admin_token.rs` (bearer realm), `packages/backend/src/lib.rs` (OpenAPI description), `packages/web/src/client/utils/adminToken.mts` (storage key), `packages/web/src/client/main.mts` and `tests/e2e/test_search_ui.spec.ts` (test global), the web UI title surfaces, the Ansible inventory group, the devcontainer volume names, the regenerated OpenAPI pair plus zod schema, and the specs/docs that name any of them.
- Why lightweight: every edit is a literal rename of an identifier or a user-facing product string. No new endpoint, request field, wire type, event, policy rule or state transition; the acceptance decisions (new name, no compatibility layer) were taken by the owner in issue #240 and are restated verbatim in the PR body.
- Risk check: the four breaks are deliberate and documented — old peers cannot negotiate the ALPN, invites minted before the change are rejected, an existing `.kinhiveignore` is no longer read, and every browser session loses its stored token. Cedar policy text and entity UIDs move with the schema in the same commit, so the policy engine and its schema cannot disagree. Gates: `cargo fmt --check`, `cargo clippy --tests -D warnings`, `pnpm test:backend`, `pnpm test:ci`.
- Follow-up: none — `spdd/**` artifacts and the `kinhive-review-2026-10` audit identifiers keep the retired names as history.

## 2026-11-04 — docs(specs): record the downstream-visibility rule as Not met

- Scope: `specs/authorization.md` (AUTH-031 in § "Re-Share Transitivity", TRUST-005 in § "Trust API Contract", TRUST-006 replacing the unnumbered Discovery Rule guarantee), `spdd/analysis/GGQPA-XXX-202610251130-[Analysis]-transitive-reshare-privacy.md` (open question 2 closed, knowledge gap resolved, ready-for-canvas checklist, linked work items).
- Why lightweight: documentation only — no source, test, API, event or wire change. The three statements record an owner decision (2026-11-04: visibility rests only on a grant naming the Space, wildcards are retired) and the current status of an invariant the code does not meet yet, so there is no implementation contract to author.
- Risk check: the spec gains three IDs and binds no test — AUTH-031, TRUST-005 and TRUST-006 all carry **Not met:**, which is the case `scripts/check-spec-ids.sh` exempts from the citation gate. AUTH-031 and TRUST-006 assert nothing new about the code; they name the three channels that currently carry a downstream peer's identity past the owner (blob requests name no Space, docs sync has no per-Space admission gate, one gossip topic per Space whose HyParView forwards `Join`). TRUST-005 states the target rule for wildcard removal (#306) and changes no code path. FETCH-003, its tests and `can_discover` self-disclosure semantics are untouched.
- Gates: `pnpm check:spec-links` (exit 0) and `pnpm exec prettier --write`/`--check` on both files (no reformat needed, check clean).
- Follow-up: #304 (blob requests bind no Space) and #306 (retire wildcard grants) track two blockers; docs-sync admission and the shared gossip topic have no story yet. AUTH-031 stays Not met until all three close, and no test is to be bound to it before then.

## 2026-11-04 — chore(trust): retire the inert announce capability and protocols

- Scope: `packages/backend/src/domain/trust_reducer.rs` (`TrustCaps::can_announce_to`, `TrustState::can_announce_to_space`, `TrustState::has_space_grant`, the announce branch of `effective_caps` and the tests that only covered them), `packages/backend/src/protocol/content_announce.rs` and `packages/backend/src/protocol/trust_announce.rs` (both modules deleted), `packages/backend/src/protocol/mod.rs` and `packages/backend/src/lib.rs` (ALPN registration and module wiring), `packages/backend/src/services/share_service.rs` (the post-apply announce call), `packages/backend/src/services/trust_service.rs` (`build_announcement_for_peer`, the announcement wire types, the `canAnnounceTo` field on the two grant projections), `packages/backend/src/store/projection_cache.rs` (`list_trust_grants_to`, the trust-announce receiver's only reader), `packages/backend/src/handlers/{trust,peer_api,join_pipeline}.rs` (the API surface and the join-time default caps), `packages/web/src/client/components/*` (the third per-space toggle and its plumbing), the regenerated OpenAPI artifacts, `specs/authorization.md` (§ "Directional Trust Model", TRUST-001, TRUST-004), `specs/sync-reconciliation.md` (FETCH-003), and the backend/web tests that exercised the flag.
- Why lightweight: removal of an inert capability and two dead protocols, not a feature. The announce hint fired only after REMOTE content was applied and fed a provider registry that is repopulated from the manifest for every granted peer on every cycle, so it added no `(space, hash, peer)` pair the next cycle would not; its only observable effect was the `/api/contentProviders` statistics. `trust-announce` had no sender call site at all. No product behaviour changes: what a peer may fetch is still decided by `can_sync_from` through `content_discovery`, and `can_discover` still drives `GET /api/trust/discoverable`.
- Wire and storage compatibility: `TrustCaps` loses a field, so a `trust_state_cache` row written before this change carries an extra JSON key. `TrustCaps` deserializes with serde's default (unknown fields ignored), so those rows still load; `POST /api/trust/grant` likewise ignores a payload's `canAnnounceTo`, asserted by `api_trust::trust_grant_ignores_the_retired_announce_field`. Retiring an ALPN only removes an accept handler — no in-flight client depends on it, and a peer that still dials it gets `connection refused` on the stream, which the sender already treats as fire-and-forget.
- Gates: `cargo fmt --all --check`; `cargo clippy --tests -- -D warnings`; `cargo check --tests`; `pnpm test:backend`; `pnpm generate:openapi:zod` + `pnpm build:web`; `pnpm check:spec-links`; web unit tests.
- Follow-up: the offer/catalog flow this removes is re-specified separately as a pull (out of scope here, as are wildcard-grant retirement and bundle grants).

## 2026-11-05 — chore(openapi): regenerate the spec for the AGPL license metadata

- Scope: `packages/web/src/client/generated/openapi.json` (`info.license`).
- Why lightweight: regenerated artifact only. `31adb20 chore(license): adopt AGPL-3.0-only` set `license = "AGPL-3.0-only"` on the backend crate, and `utoipa` copies the crate license into `info.license`, so the committed document still claimed an empty license name while the binary emits the SPDX identifier. No source, route, schema or behaviour change: the diff is `"name": ""` → `"name": "AGPL-3.0-only"` plus `"identifier"`.
- Risk check: regenerated with `pnpm generate:openapi` against `origin/main` (`63f46a8`), not hand-edited. Only `openapi.json` moves — `openapi.d.ts` and `openapi.zod.mts` derive from paths/components, not `info`, and came out byte-identical. `pnpm check:openapi:generated` is green on the result. The web client does not read `info.license`; typecheck unaffected.
- Follow-up: none. `check:openapi:generated` only runs in the release-e2e leg of the full `CI` workflow, which is why the stale artifact reached `main` through #303.

## 2026-11-05 — docs(auth): state that revocation keeps the live transport in open mode

- Scope: `specs/authorization.md` (new invariant AUTH-022, peer-revocation and ticket-revocation sections), `docs/10-deployment.md` (operator line), `docs/e2e-sync-flow-diagram.md` (revocation flow), `packages/backend/src/auth.rs` (documented no-op in open mode + registry docs), `packages/backend/tests/auth_hook.rs` (`open_mode_revocation_keeps_the_live_connection`, `strict_mode_revocation_closes_the_live_connection`), `packages/backend/tests/common/three_peer.rs` (`loopback_addr`), `packages/backend/tests/revocation_transport.rs` (`revoked_peer_in_open_mode_keeps_its_connection_and_new_fetch_is_denied`).
- Why lightweight: the story is a decision record, and the decision is already in the issue (option A, owner comment 2026-11-04). The deliverable is the invariant plus the tests that bind it; the only code change is one guard line making `AuthHook::disconnect_peer` a no-op in open mode, which is what the invariant requires. No new API, schema, event or wire variant.
- Risk check: the guard removes a close that open mode performed on every revocation path (`peer_service::revoke_peer`, `revoke_peer_share`, the cascade sweeps, ticket and entitlement revocation all call `disconnect_peer` unconditionally, and connections are tracked in both modes). Measured: with the guard removed the new `revocation_transport` test fails on "revoking a peer in open mode must not close its live connection", so the test is not vacuous and the previous behaviour is the one the spec now forbids. Strict mode keeps the close (`strict_mode_revocation_closes_the_live_connection`).
- Gates: `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `cargo nextest` (`auth_hook` 7/7, `revocation_transport` 1/1, full `pnpm test:backend`), `pnpm check:spec-links`, `prettier --check` on the edited markdown.
- Follow-up: doc-level metadata still replicates to a revoked peer after revocation — revocation cannot recall the namespace key obtained at join time — so the spec states that consequence instead of claiming the peer sees nothing new. Closing that gap is the separate metadata-scoping work, not this decision.

## 2026-11-06 — fix(e2e): read the two peer web ports from the environment

- Scope: `tests/e2e/test_search_ui.helpers.ts` (`E2E_WEB_PORT`, `E2E_PEER_WEB_PORT`, `readPort`), `tests/e2e/test_search_ui.spec.ts` (peer configs, readiness probe, direct peer-2 URLs), `playwright.config.ts` (`baseURL`), `docs/07-testing-strategy.md` (port isolation section).
- Why lightweight: test-harness configuration only — no product behaviour, API, schema, event or wire change. The suite keeps its defaults (3001/3002) and gains an escape hatch for a host where those ports are already taken.
- Risk check: the only behavioural difference is which two TCP ports the harness binds, and only when the env vars are set; with them unset the suite runs exactly the ports it ran before. Measured on this host: default run 14/14 passed; with unrelated `http.server` listeners holding 3001 and 3002, the unmodified invocation reproduces the reported failure (`EADDRINUSE 127.0.0.1:3001`, `1 failed / 13 did not run`) while `E2E_WEB_PORT=3101 E2E_PEER_WEB_PORT=3102` passes 14/14 with those listeners still up.
- Follow-up: none. The backend stats ports (46816/46817) and the compose specs keep their fixed values; `E2E_WEB_PORT` must stay equal to the peer-1 `WEB_PORT` Playwright's `baseURL` uses, which one variable now covers.

## 2026-11-07 — docs(spdd): archive the SPDD migration plan

- Scope: `docs/spdd-migration.md` (stub), `spdd/archive/spdd-migration.md` (moved record), `.github/copilot-instructions.md` (Reference Docs label), `docs/spdd-guideline-audit-checklist.md` (scope note).
- Why lightweight: docs-only move. The historical record is preserved; the only edit inside it is one relative link so the "current workflow" pointer still resolves from `spdd/archive/`. No code, behaviour, API, schema or normative spec changes.
- Risk check: the new stub points at the current workflow, `AGENTS.md`, the norms templates and the living specs; the archive is not linked as current guidance. Ran `pnpm check:spec-links` and a repo-wide grep for `spdd-migration` references.
- Follow-up: none.

## 2026-11-08 — docs(specs): make the conformance audit incremental with a cursor

- Scope: `specs/conformance-audit.md` (audited-through cursor, checklist step 0, first-run note), `spdd/review/waivers/2026-11-08-conformance-audit-cursor.md`.
- Why lightweight: docs-only spec edit. It adds an audit procedure and its cursor; no code, API, schema or runtime behaviour changes, and the existing `CONFORM-NNN` entries are untouched.
- Risk check: the copy-pasteable command was extracted from the document and run verbatim twice — without a cursor (90-day fallback, grouped output recorded in the PR) and with the cursor set (delta reduced to the audit's own file). `scripts/check-spec-links.sh` exits 0 and `prettier --check` passes.
- Follow-up: none.

## 2026-11-08 — fix(specs): stop counting <…> placeholders as path claims

- Scope: `scripts/check-spec-paths.sh` (classify angle-bracket tokens as advisory placeholders, report the count, cover it in `--self-test`), `specs/conformance-audit.md` (step 5 wording), `docs/spdd-workflow-reference.md` (§ Living Spec Conventions, Path rot).
- Why lightweight: tooling bugfix restoring a gate that two individually green PRs broke on merge. No product behaviour, API, schema, event or wire change.
- Risk check: the only classification change is that a token containing `<` or `>` is skipped as advisory instead of treated as a path claim; the self-test still proves an absent real path fails with spec:line and path, that an allowlisted absence passes, and that a reasonless entry fails. Measured on the merged tree: `bash scripts/check-spec-links.sh` exits 1 on `origin/main` (`specs/conformance-audit.md:35: specs/<name>.md does not exist`) and exits 0 on this branch.
- Follow-up: none.

## 2026-11-09 — chore(spdd): archive a superseded analysis

- Scope: `spdd/analysis/…event-sourcing-adoption-roadmap.md` → `spdd/archive/analysis/`, link rewrites in the reducers analysis, `spdd/archive/User-story-9/…`, `spdd/archive/spdd-migration.md`; `docs/spdd-workflow-reference.md`; `.github/copilot-prompts/spdd-analysis.md`.
- Why lightweight: docs/process only. One superseded analysis is archived by `spdd-archive.sh`, and the workflow/prompt now require a `## Status` block (`State`, `Readiness`, `Source`, plus `Superseded-by` when applicable). No code, spec, behaviour, API or schema change.
- Risk check: `spdd-archive.sh` performed the move and rewrote the references it found; the staged diff is four files plus the move. `pnpm check:spec-links` passes; Prettier passes.
- Follow-up: existing analyses get status headers during the in-place triage (Q7), not in this change.

## 2026-11-09 — fix(specs): renumber the re-share block to AUTH-032..AUTH-040

- Scope: `specs/authorization.md` (§ Transitive Re-Share Write Forward, AUTH-016 cross-reference), `specs/conformance-audit.md` (CONFORM-001/002 findings), `packages/backend/tests/reshare_write_forward.rs` (Spec: citations only).
- Why lightweight: the ID collision is a bookkeeping defect, not a behaviour change. PR #313 landed AUTH-022..AUTH-030 next to the AUTH-022 that the revocation-transport change already owns; the later block is renumbered to the next free range and its citations follow. No statement text, test body or code path changes.
- Risk check: `bash scripts/check-spec-links.sh` passes with "ID integrity clean" (was: ID integrity gate 1 finding, duplicate AUTH-022, CI run 42548143168); every renumbered ID keeps its bound test, and the revocation AUTH-022 keeps all its existing citations (`auth_hook.rs`, `revocation_transport.rs`, `src/auth.rs`, `docs/10-deployment.md`).
- Follow-up: archived planning artifacts under `spdd/analysis/` and `spdd/prompt/` still name the old range; they are dated records, not the living surface.

## 2026-11-09 — docs(specs): add a contents list to the authorization spec

- Scope: `specs/authorization.md`.
- Why lightweight: TOC only. No heading, statement, `*-NNN` ID or bound test changes; the 143 `§` citations stay valid.
- Risk check: `pnpm check:spec-links` passes with 123 normative statements, all with IDs; Prettier passes.
- Follow-up: none.

## 2026-11-09 — docs(comments): shorten the largest comment blocks

- Scope: `packages/backend/src/reconciler.rs`, `packages/backend/src/fs/watcher.rs`, `packages/backend/src/fs/watcher_config.rs`, `packages/backend/src/sync/name_policy.rs`, `packages/backend/src/sync/apply.rs`, `packages/backend/src/sync/safe_root.rs`, `packages/backend/src/sync/mod.rs`, `packages/backend/src/services/share_service.rs`, `packages/web/src/client/components/ShareDetails.tsrx`.
- Why lightweight: comment-only pass from the Opus 2 review. No executable statement, signature, behaviour, API or schema change; only module/function docs and one component contract.
- Risk check: `cargo fmt --check` and `cargo check -p kinhive-backend` pass. The touched Rust files only change doc comments; the TSRX file only gains a comment block.
- Follow-up: none.

## 2026-11-09 — chore(deploy): deploy the published latest images instead of repository digest pins

- Scope: `docker-compose.prod.yml` (the application image defaults are the published `:latest` tags; the third-party Caddy version pin stays), `infra/roles/kinhive` (explicit image-repository defaults, `kinhive_image_tag` defaults to `latest`, the compose-pin slurp/assert is gone, the plan always takes a tag), `infra/playbooks/deploy.yml`, `scripts/release.sh` (`deploy` without a tag deploys `latest`), `scripts/release-state.sh` (new `pin` command records a manual stack's digests in `.env`), `scripts/deploy-gate.sh` (the `images`/`binary` gates read the host `.env` or the release record instead of the compose default), `scripts/check-image-pins.sh` (asserts the compose defaults are `:latest`, keeps the pnpm pin check, drops the compose-vs-docs digest equality), `infra/tests/release-local.{sh,yml}` (latest-resolution and `pin` coverage), `docs/10-deployment.md`, `infra/README.md`.
- Why lightweight: deployment tooling, one compose file and docs; no application code, HTTP contract, schema or event change.
- Risk check: `infra/tests/release-local.sh` (throwaway registry, two fixture releases, the real role) passed with 0 failures — tag deploy, idempotent re-deploy, tag switch, rollback, a failed backup aborting before anything is replaced, an untagged deploy resolving `latest`, `latest` moving and an untagged deploy following it, the plan reporting a `tag` deploy, `release-state.sh pin` writing both digests into `.env` while keeping the other lines, and the `images` gate accepting the recorded release. `bash -n` on the four scripts, `ansible-playbook --syntax-check` on the plays and `scripts/check-image-pins.sh` pass. Live: `scripts/release.sh deploy` (no tag) ran on both hosts — the plan reported `already running latest (tag)` and the deploy gate PASSed all six gates against the `.env` record; both hosts record tag `latest` with the published digests and the installed compose defaults to `:latest`.
- Follow-up: the Caddy image keeps its digest pin (third-party version pin, not a release); `check-image-pins.sh` enforces only the application defaults. A release is now `scripts/release.sh deploy` with no tag — no pin-bump commit.

## 2026-11-09 — docs: add contents lists to the long runbooks

- Scope: `docs/10-deployment.md`, `docs/07-testing-strategy.md`, `docs/spdd-workflow-reference.md`.
- Why lightweight: navigation only. Adds a `## Contents` block to each; no prose, command, heading or rule changes.
- Risk check: `pnpm exec prettier --check` passes on all three. Every TOC entry targets an existing `##` heading.
- Follow-up: none.

## 2026-11-09 — refactor(backend): split lib.rs into app_state.rs, routes.rs and startup.rs

- Scope: `packages/backend/src/lib.rs` (944 lines) split into `packages/backend/src/app_state.rs` (90 lines: `AppState`, `ServerHandles` and their impls), `packages/backend/src/routes.rs` (199 lines: `build_router`, `ApiDoc`, `SecurityAddon`) and `packages/backend/src/startup.rs` (561 lines: node identity, endpoint construction, the `create_app*` factories and their tests). `lib.rs` is now a 152-line composition root holding the module map, the public re-exports and `run`. Stale-path updates in `specs/operator-auth.md`, `specs/endpoint-runtime.md`, `docs/05-project-structure-and-guidelines.md`, `README.pl.md` and `packages/backend/README.md`.
- Why lightweight: pure module move. Every struct, impl and function body is copied unchanged — the only textual edits inside moved code are the route-table block becoming `routes::build_router(state)` and its call site in `startup::create_app_from_endpoint`. `lib.rs` re-exports `AppState`, `ServerHandles`, `ApiDoc`, `create_app`, `create_app_with_state`, `create_app_from_endpoint`, `load_or_create_secret_key` and keeps `run`, so every existing `crate::...` and `kinhive_backend::...` path stays valid and the public API is unchanged.
- Visibility edits: `ServerHandles`'s four non-public handle fields (`iroh_router`, `auth_enforce_handle`, `blob_auth_handle`, `compaction_handle`) became `pub(crate)` so `startup::create_app_from_endpoint` can construct the struct; `stats_bind_hosts` and `shutdown_signal` became `pub(crate)` for `lib::run`; `ApiDoc` and `SecurityAddon` became `pub(crate)` and are re-exported as `pub(crate) use routes::ApiDoc`. Nothing outside the crate gains access.
- Risk check: `cargo check -p kinhive-backend --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `cargo doc --no-deps` (no new warnings) and `pnpm test:backend` (558 passed, 10 skipped) pass. `pnpm generate:openapi` leaves `openapi.json`, `openapi.d.ts` and `openapi.zod.mts` byte-identical, which proves the route table and schema registration did not change. `pnpm test:e2e:quick` passes (14 tests).
- Follow-up: none.

## 2026-11-09 — refactor(store): split the mirror-state schema into a module

- Scope: `packages/backend/src/store/mirror_state.rs` becomes `packages/backend/src/store/mirror_state/{mod.rs,migrations.rs}`. The schema DDL and `init_schema` move verbatim into `migrations.rs`; the store, its cursor, the query methods and their tests stay in `mod.rs`. Path references follow the new module in `.github/instructions/backend.instructions.md`, `.github/copilot-prompts/spdd-reasons-canvas.md`, `docs/05-project-structure-and-guidelines.md`, `packages/backend/README.md` and `packages/backend/src/sync/README.md`.
- Why lightweight: pure module move with no behaviour change. The DDL text is byte-identical, `init_schema` keeps its name, visibility and call site in `load`, and no type, query, signature or public path changes.
- Risk check: `cargo fmt --check` and clippy pass. `pnpm test:backend` reports 559 passed / 10 skipped (558 / 10 on `main`; the added test is the one below). `migrations::tests::opening_an_old_schema_database_creates_current_tables_and_keeps_rows` was written and green before the move: it opens a database carrying only the original `mirror_entries` and `sync_conflicts` tables, asserts the rows survive, and asserts every table this build uses is created. `pnpm generate:openapi` leaves both generated artifacts byte-identical.
- Follow-up: none.

## 2026-11-09 — refactor(reconciler): split reconciler.rs into a reconciler/ module

- Scope: `packages/backend/src/reconciler.rs` (removed), `packages/backend/src/reconciler/{mod.rs,engine.rs,plan.rs,streaming.rs}` (added), plus stale-path updates in `packages/backend/README.md`, `scripts/test-backend-related.sh`, `.github/copilot-instructions.md`, `.github/instructions/backend.instructions.md` and `.github/copilot-prompts/spdd-reasons-canvas.md`.
- Why lightweight: pure module move. Type and function bodies are copied unchanged and re-exported from `mod.rs`, so `crate::reconciler::*` and every handler/integration-test import stay valid; there is no new logic, signature, public path, API or schema change. The only visibility edit is `SortMergeReconciler::new` becoming `pub(super)` so the sibling `plan` and `streaming` modules can construct it; the other edits point docs and the test-selector map at the new directory.
- Risk check: `cargo check -p kinhive-backend --all-targets`, `cargo fmt --check` and `pnpm test:backend` pass. The module doc keeps the condensed header from the comment-only pass; the streaming entry point's doc became the `streaming.rs` module doc.
- Follow-up: none.

## 2026-11-09 — docs(e2e): refresh the sync-flow diagrams

- Scope: `docs/e2e-sync-flow-diagram.md`, `docs/07-testing-strategy.md` (one cross-link).
- Why lightweight: docs-only refresh. The diagrams now name the current ALPN, watcher/read-sync timer defaults, snapshot column and claim event set; no code, API, schema or normative spec changes.
- Risk check: all 11 Mermaid blocks re-rendered successfully; `pnpm exec prettier --check` passes. `pnpm check:spec-links` still reports one pre-existing duplicate `AUTH-022` in `specs/authorization.md`, untouched by this change.
- Follow-up: none.

## 2026-11-09 — docs(specs): add a TOC and rationale to the UI spec

- Scope: `specs/ui-components.md`.
- Why lightweight: spec structure only. Adds a contents list and a `## Rationale` appendix; every normative statement and its `*-NNN` ID is untouched, and no bound test changes.
- Risk check: `pnpm check:spec-links` passes with 123 normative statements, all with IDs; Prettier passes. The appendix only records decisions already present in the spec.
- Follow-up: `specs/authorization.md` gets the same treatment separately, without renaming its `§` headings (143 section citations).

## 2026-11-10 — fix(web): submit the admin token gate on Enter and surface a rejected token

- Scope: `packages/web/src/client/components/AdminTokenGate.tsrx` (token field and action moved into one form; rejection notice), `packages/web/src/client/utils/adminToken.mts` (rejection flag in `sessionStorage`, set on the `401` path), the `admin.rejected` string in `packages/web/src/client/i18n/en.mts` and `packages/web/src/client/i18n/pl.mts`, the full Polish dictionary in `pl.mts` (review asked for natural Polish instead of English fallbacks), the new `packages/web/src/client/components/__tests__/AdminTokenGate.test.mts`, `packages/web/src/client/utils/__tests__/adminToken.test.mts`, the gate scenario in `tests/e2e/test_search_ui.spec.ts`, and the WEBGATE-003 statement in `specs/web-infrastructure.md` with its citation from `specs/operator-auth.md`.
- Why lightweight: root-cause bugfix plus copy. The input had no way to submit except the button's `onClick`, and the `401` handler reloaded into the same gate with no explanation. The change wires the existing `unlock()` to a form submit, records a one-shot `sessionStorage` flag on the `401` path that the gate renders once, and replaces the remaining English values in the shipped Polish dictionary; no API, schema, authorization or backend path is touched.
- Risk check: `pnpm --filter @kinhive/web test:unit` exit 0 (247 tests), `pnpm --filter @kinhive/web test:integration` exit 0 (28 tests), `pnpm exec playwright test test_search_ui.spec.ts` exit 0 (15 tests, including the new gate scenario), `pnpm build:web` (`tsrx-tsc` + vite) exit 0, `eslint` and `prettier --check` on the changed files exit 0, `bash scripts/check-spec-links.sh` exit 0. Both component tests fail when the submit handler or the notice block is removed (red-green checked).
- Follow-up: none.

## 2026-11-10 — chore(ci): pin rust-analyzer to check and close out Story 40 levers

- Scope: `.vscode/settings.json` (set `rust-analyzer.check.command` to `"check"`) and `docs/09-ci-performance-analysis.md` (record items 5, 6 and 8 as not adopted with current `ci.yml` / `devcontainer.json` line references, and mark item 10 as shipped).
- Why lightweight: editor configuration one-liner and reference documentation refresh closing out the remaining items of Story 40 (#161). No runtime, protocol, schema or CI workflow behavior changes.
- Risk check: `prettier --check` passes on `.vscode/settings.json`, `docs/09-ci-performance-analysis.md` and this waiver file; `check-image-pins` and `check-spec-links` exit 0. Workspace discovery remains rooted at `/Cargo.toml` so future workspace crates are picked up without `linkedProjects` drift.
- Follow-up: when #374 adds `kinhive-protocol` to root `Cargo.toml`, include its `Cargo.toml` and dummy `src/lib.rs` in `packages/backend/Dockerfile` as noted in section 8.

## 2026-11-10 — fix(e2e): derive the dialog close label from the shipped dictionary

- Scope: `tests/e2e/test_search_ui.helpers.ts` (new `DIALOG_CLOSE` constant read from `t("a11y.close")`, used by `closeShareDetails` and `openShareDetails`) and `tests/e2e/test_search_ui.spec.ts` (the folder-details scenario closes the dialog through the same constant). No application code changes.
- Why lightweight: test-selector repair. The root release-e2e suite asserted the English accessible name `Close` while `packages/web/src/client/i18n/index.mts` activates `dictionaries.pl`, where `a11y.close` is `Zamknij`; every close-button step failed with `element(s) not found`. Deriving the name from the dictionary removes the literal instead of swapping it for another one. No API contract, schema, authorization or backend path is touched.
- Risk check: `pnpm exec tsc -p tsconfig.json --noEmit` (exit 0) proves the cross-package `.mts` import type-checks under the root e2e project, and `prettier --check` passes on both files. Behavioural proof on this branch: `pnpm test:e2e` → `15 passed (14.4s)` (was 5 failed / 10 passed on `main`), and `pnpm test:ci` exit 0 — spec-link audit passed, web unit 247/247, integration 28/28, e2e 15/15. A future selector drift fails the suite instead of passing silently.
- Follow-up: none. The `packages/web/e2e/ui-smoke.spec.mts` suite already derives the same label and is out of scope here.

## 2026-11-10 — fix(backend): every invite issuance allocates its own entitlement

- Scope: `packages/backend/src/services/share_service.rs` (`issue_ticket` no longer returns the existing `Pending` ticket's entitlements verbatim; `extend_pending_ticket` appends a fresh `EntitlementCreated` batch and raises the ticket's `max_uses` with `ConstraintsUpdated { new_max_uses }` to one claim per claimable link), `packages/backend/src/domain/ticket_policy.rs` (`max_uses_of` / `set_max_uses` constraint helpers), `packages/backend/src/store/projection_cache.rs` (uses the shared helper instead of a local copy), `packages/backend/tests/api_tickets.rs` (the Pending-ticket determinism test now asserts one ticket row and three distinct entitlements), `packages/backend/tests/claim_security.rs` (three links redeemed by three nodes; a link minted before a claim survives it), `specs/ticket-lifecycle.md` (§ Ticket Issuance, § Ticket Determinism and Conflict Handling, § Entitlement Creation), `specs/authorization.md` (§ Entitlement Model).
- Why lightweight: bugfix with a reproduced root cause and no API, schema or event-shape change. The ticket string is deterministic per doc+mode+node, so `issue_ticket` reused the `Pending` ticket row — correctly — but then handed back the entitlements a previous call had already minted. Two invites for one Space therefore returned the same string and the same `entitlementId`; the first recipient's claim bound that entitlement to its node and every other recipient was refused (`entitlement bound to a different node`). The same call also left the ticket at `max_uses: 1`, so a fresh entitlement would have been unusable anyway: the claim gate judges the ticket policy against the number of consumer bindings.
- Risk check: the new tests fail on `fe1b291` with identical invite strings (`claim_security::three_invites_for_one_space_admit_three_distinct_nodes`, `claim_security::invite_minted_after_a_claim_stays_claimable`, `api_tickets::create_invite_allocates_a_fresh_entitlement_per_call`) and pass with the change. Claim-time semantics are untouched: the ceiling is only ever raised (`max_uses_of` guard, saturating adds, never below the consumer count), each entitlement keeps `max_uses: 1`, a revoked ticket still answers 409, and `claim_security::reclaim_by_the_bound_node_stays_idempotent` plus `ticket_consumed_by_a_join_denies_a_remote_claim_on_a_reissued_entitlement` stay green.
- Follow-up: a link minted while the ticket is `Claimed` still takes the re-issue path, whose window keeps the ticket's `max_uses`, so that fresh entitlement is denied at the claim gate by design (AUTH-019, "re-sharing does not refund consumer slots"). Re-issue windows are out of scope for this card.

## 2026-11-10 — fix(backend): joined spaces rebuild a stalled doc sync session

- Scope: `packages/backend/src/handlers/join_pipeline.rs` (the joined-space supervisor replaces the neighbour re-dial loop: it tracks whether a sync round reports a result, rebuilds the session with `leave` + `start_sync` when a round stays unfinished, and only resets its backoffs on a finished round), `packages/backend/tests/sync_session_recovery.rs` (new regression test with a stalling peer), `scripts/test-backend-related.sh` (`src/handlers` maps to the new test binary), `specs/sync-reconciliation.md` (§ Watcher Restoration on Startup describes the supervisor and the rebuild).
- Why lightweight: bugfix with a reproduced root cause and no API, schema or policy change. The docs engine keeps one in-memory session per `(space, peer)`; a round that ends without a finished exchange leaves that pair marked as running, and every later `start_sync` for it is dropped locally, so the space stops syncing until the process restarts (upstream iroh-docs#121, fix PR iroh-docs#111 unmerged; the refusal is reported as a close error, iroh-docs#122). The supervisor detects the unfinished round and rebuilds the session, which is what a restart did for the whole node.
- Risk check: the new test fails on the unfixed supervisor ("the peer was asked 1 time(s) and never again") and passes with the rebuild (peer asked again, entry replicated). Rebuilds are bounded by a 15 s round timeout and a 15 s → 300 s backoff, and a healthy space never reaches the timeout because every finished round clears it. Restart/owner-restart suites stay green.
- Follow-up: when iroh-docs ships #111/#122, the rebuild becomes a fallback rather than the only recovery; re-check the round timeout then.

## 2026-11-10: chore(hooks): wire secret-guard into pre-commit and commit-msg

- Scope: `scripts/hooks/secret-guard.sh` (new), `scripts/tests/secret-guard.test.sh` (new) and `lefthook.yml` (`secret-guard` in `pre-commit` and `secret-guard-msg` in `commit-msg`).
- Why lightweight: deterministic Git hook tooling completing Acceptance Criterion 4 of Story 75 (#190), where `chore/secret-guard-hook` had remained unmerged before the `bcab1f1` history rewrite. No application runtime, API or specification behavior changes.
- Risk check: `bash scripts/tests/secret-guard.test.sh` passes all 5 assertions (silent no-op when `SENSITIVE_PATTERNS_FILE` is absent, CRLF and `#` comment parsing, staged index blocking with `<redacted>` output, unstaged working-tree isolation, and commit-message blocking ignoring git `#` comment lines); `prettier --check` passes on `lefthook.yml` and this waiver file; `lefthook install` and commit hooks run cleanly.
- Follow-up: keep `SENSITIVE_PATTERNS_FILE` populated with the real infrastructure identifiers (never placeholders) on machines that hold private deployment configuration.

## 2026-11-10 — fix(web): validate ui-smoke API mocks against the generated schema

- Scope: `packages/web/e2e/ui-smoke.spec.mts` (the `MOUNTS_WITH_FILE_BINDS` fixture, the nodeInfo readiness stub, and every `route.fulfill` payload now goes through `mockedPayload`) and the new `packages/web/e2e/api-mocks.mts` (endpoint-to-schema map built from `schemas` in the generated `openapi.zod.mts`, plus the validating helper).
- Why lightweight: test-only fixture repair plus a guard. Story 253 added the required `isDirectory` field to the mounts response, the spec's fixtures kept the old shape, and the mounted `/api/mounts` mock was rejected by the client so every mounts-dependent scenario timed out downstream. The helper parses each mocked payload with the same generated schemas the live client uses and throws at the fixture with the failing paths, so a future schema change fails loudly instead of surfacing as a UI timeout. No product code, API contract, schema, authorization or backend path is touched.
- Risk check: `pnpm exec tsc` over the e2e tree exit 0; `pnpm build:web` exit 0; `pnpm --filter @kinhive/web test:unit` exit 0; `pnpm exec prettier --check` on both files exit 0. Live NAS run with a seeded admin token (`UI_BASE_URL` + `UI_ADMIN_TOKEN_FILE`, throwaway config outside git): both mounts-dependent scenarios pass on desktop and mobile (4/4), and the full suite's pass count rises as recorded in the PR. Negative control: dropping two `isDirectory` fields from the fixture makes the guard fail with `mock for /api/mounts does not match the generated schema: 0.isDirectory: …; 1.isDirectory: …` before any UI assertion runs.
- Follow-up: none.

## 2026-11-10 — fix(web): assert the shipped Polish copy in ui-smoke

- Scope: `packages/web/e2e/ui-smoke.spec.mts` (every asserted label is derived from the active dictionary through `t()`/`tf()`; the deploy-gated boot-shell scenario states which shell it asserts and runs from a clean session), `packages/web/src/client/i18n/en.mts` and `packages/web/src/client/i18n/pl.mts` (new `a11y.close` key), `packages/web/src/client/components/Modal.tsrx` (the icon-only close control takes its accessible name from the dictionary), `packages/web/src/client/components/__tests__/Modal.test.mts` (locates that control by class instead of the English label).
- Why lightweight: test-copy drift repair plus one accessible-name string. The suite asserted English literals while the product ships Polish (`i18n/index.mts` activates `dictionaries.pl`), so a translation became a wall of UI-regression failures. No API contract, schema, authorization or backend path changes; the visible copy contract is unchanged — the dialog already announces "Anuluj"/"Udostępnij" and the new key reuses the wording the icon-only control carried in English.
- Risk check: local run of the suite against a current bundle (`pnpm build:web`) on a loopback backend, with the admin token seeded from a throwaway Playwright config outside git: 29 passed / 16 failed / 11 skipped before, 45 passed / 0 failed / 11 skipped after. The five copy-dependent scenarios (`navigates all six tabs`, `theme toggle …`, `opens and closes the Share folder form`, `invite meta …`, `mobile: modal fits the viewport …`) turned green on desktop and mobile, and `the folder details view copies the full folder ID`, `mobile: no horizontal overflow on any tab` and `mobile: a long-path share card …` followed for the same reason. The translated suite runs in 28 s instead of 4.2 min because no assertion waits out a 60 s click timeout. Also green: `pnpm exec tsc` over the e2e tree (temporary project config, not committed), `pnpm build:web`, `pnpm --filter @kinhive/web test:unit` (247 passed), `pnpm lint`, `prettier --check` on every changed file.
- Follow-up: the deploy-gated boot-shell scenario still needs an owner call — keep it as a post-fix assertion, scope it to pre-fix bundles, or drop the gate. Its copy now names the state it asserts, and it no longer inherits a seeded session that skips the shell.

## 2026-11-11 — fix(auth): the sweep Cedar-evaluates a bound pending entitlement

- Scope: `packages/backend/src/services/peer_service.rs` (`enforce_authorization_once` re-judges every entitlement that still serves a grantee — `claimed`, or `pending` with `grantee_node_id` bound — against its Cedar policy through the shared `cedar_access_valid` helper, and the `Expired` branch keeps its lapsed-link behaviour), `packages/backend/tests/api_grants.rs` (new `bound_pending_entitlement_past_access_window_cascades_once`), `specs/authorization.md` (§ Periodic Authorization Enforcement step 1 and the AUTH-011 bound-test list, § Entitlement Lifecycle matrix `pending` / `sweep-tick`).
- Why lightweight: bugfix with a reproduced root cause and no API, event or schema change. An `expires_after` constraint is rendered into the entitlement's Cedar policy text and never into `expires_at`, and a multi-use entitlement drops back to `pending` after its first consumer. The sweep only evaluated Cedar for `claimed` rows, so a bound, partially used entitlement kept its grant past the access window (API-only: the web client always sends `expiresAt`, and an explicit deadline does land in `expires_at`).
- Risk check: the new test fails before the change (`left: 0, right: 1` — no grant removed after the window) and passes after it; the second sweep removes nothing and the `EntitlementExpired` activity event fires once, so the terminal marker keeps AUTH-011 intact. `expiresAt` tickets are untouched: their deadline still expires from the projection, and the new branch judges the same policy text the claimed branch already judged.
- Follow-up: the deadline-aware wake schedule still reads only `expires_at`, so a constraints-only window is caught by the fallback sweep instead of waking the loop at its deadline. That matches the claimed branch and is out of this card's scope.

## 2026-11-11 — fix(invites): each invite reports its own creation time and whether it is bound

- Scope: `packages/backend/src/store/projection_cache.rs` (`materialize_ticket_projection` now sets `StoredEntitlement.created_at` from the folded `EntitlementCreated` event's own `StoredEvent.created_at` instead of `ticket_ref.created_at`), `packages/backend/src/api_types.rs` (`InviteListItem.bound`), `packages/backend/src/handlers/invites.rs` (projects `bound` from `grantee_node_id.is_some()`), `packages/backend/tests/projection_cache_tests.rs` and `packages/backend/tests/api_invites.rs` (one case each), the generated OpenAPI artifacts, `packages/web/src/client/{invite-lifetime.mts,components/ShareDetails.tsrx}` (revoke wording keyed on `bound`, the "Created" row restored beside the status badge), their tests and the `details.inviteCreated` entry in both dictionaries, and `specs/ticket-lifecycle.md` § "Invite Link Lifetime".
- Why lightweight: two presentation defects with a clear root cause, no new business logic. The projection stamped every entitlement with the ticket's creation time, so all invites on one ticket reported the same date; the envelope timestamp was always there, only the projection read the wrong field. `InviteListItem` exposed no grantee state, so a bound multi-use entitlement — still `Pending` — read "Active" and offered "Revoke invite". No new event, field on the log, endpoint or authorization rule: `bound` is derived from `grantee_node_id`, which the projection already tracks.
- Risk check: the new `projection_cache_tests::two_invites_on_one_ticket_project_their_own_event_times` fails on the unpatched projection (`left: "2026-01-01T00:00:00Z", right: "<event time>"` — the ticket's creation time) and `api_invites::invite_list_reports_whether_each_invite_was_redeemed` fails without the `bound` projection (`left: Bool(false), right: true`); both pass with the fix. `claim_security::reissue_window_survives_projection_rebuild` asserted the projected entitlement's `created_at` equalled the create response's `createdAt`, which only held because both read the ticket's timestamp; the two clocks differ in precision (service `to_rfc3339` nanoseconds, envelope `strftime` milliseconds), so the assertion now checks the intent it was guarding — the entitlement is anchored to the re-issue and not to the earlier lapsed issuance — instead of field identity. Legacy rows are unaffected in behaviour: the envelope exists for every event ever appended (`events.created_at` defaults to `strftime`), so a pre-existing entitlement picks up its real append time rather than the ticket's. `cargo clippy --tests -- -D warnings` clean, full `cargo nextest run` clean, `cargo fmt --check` clean, web unit suite 255 passed, `pnpm exec prettier --check` clean on the touched web/spec files, `bash scripts/check-spec-links.sh` exit 0.
- Follow-up: none. The sibling findings from the same review round live on their own cards.

## 2026-11-11 — test(backend): state the memory budgets in MiB

- Scope: `packages/backend/tests/memory_budget.rs` (the budget constants are written as `N * 1024` KiB instead of a decimal approximation of the same name, and every comment saying "MB" says "MiB"), `spdd/analysis/GH-390-*` and `spdd/prompt/GH-390-*` (the same wording in the measured numbers and the R6 constraint).
- Why lightweight: a review follow-up on #393 with no behaviour to design — the owner reads "MB" as MiB, so the labels now match the unit the numbers were always measured in. No production code, no new constant, no new test.
- Risk check: every budget moves up by 2.4% (256 000 → 262 144 KB) while the measured growth is two orders of magnitude below it (C4 9 128 KB and 5 288 KB, C5 1 320 KB), so the ceilings still fail on the pre-fix behaviour (567 MiB / 795 MiB). `cargo check --tests`, `cargo clippy --tests -D warnings` and `cargo fmt --check` are clean on the branch.
- Follow-up: none. The `*_KB` constant names and the `APPLY_BATCH_BYTE_BUDGET_MB` env var keep their names — `config.rs` already documents that variable as MiB.

## 2026-11-11 — fix(tickets): a re-issue adopts the re-share window's claim cap

- Scope: `packages/backend/src/domain/ticket_reducer.rs` (the `Pending` + `ReIssued` arm now takes `max_uses` from the event's `window.constraints`, via the new `reissued_max_uses` helper, falling back to the cap already in force when the window is absent or sets none), `packages/backend/tests/reducer_tests.rs` (two reducer cases: adopt the window cap, keep the current cap when the window sets none) and `packages/backend/tests/claim_security.rs` (one end-to-end case plus the `create_invite_with_window` helper), and `specs/ticket-lifecycle.md` § "Re-Issue State Transitions" / the `Pending` row of the state matrix.
- Why lightweight: a bugfix with a clear root cause and no new business logic. The reducer kept the old `max_uses` on `ReIssued` while the projection adopted the re-share window's constraints, so the two views of one ticket could disagree; the fix makes the reducer read the same window the projection already reads. No new event, field, endpoint, schema or authorization rule — the `ReIssued` event already carried `window.constraints`, and AUTH-019 (a bound consumer is never refunded) is preserved unchanged.
- Risk check: the new `claim_security::reissued_single_use_window_replaces_a_raised_cap` fails on the unpatched reducer (`left: Pending, right: Claimed` — the ticket stayed pending with an exhausted policy after one claim) and passes with it; `cargo test --test reducer_tests` 74 passed; `cargo check --tests -p kinhive-backend` clean; `cargo clippy --tests -- -D warnings` and `cargo nextest run` clean (see the PR for the run output); `bash scripts/check-spec-links.sh` exit 0. The absent-window path is unchanged by construction (`unwrap_or(current)`), so pre-`window` event logs replay identically.
- Follow-up: none. The sibling findings from the same review round live on their own cards (R7: the enforcement sweep must Cedar-evaluate bound `Pending` entitlements).

## 2026-11-11 — fix(backend): allow-list the invite payload key set in the re-share test

- Scope: `packages/backend/tests/reshare_write_forward.rs` (`every_re_share_ticket_is_read_mode_at_the_transport_layer` replaces its exact key-set expectation with an allow-list plus a required-key presence check, so an unexpected key fails the test by name and a missing one cannot pass silently; both sets are read off `SpaceInvite` itself via two fixtures rather than spelled out as string literals, so a new struct field breaks the fixture at compile time).
- Why lightweight: test-expectation repair with a reproduced root cause and no product change. #379 added `SpaceInvite::link_expires_at` and `create_invite` always populates it, so the pinned key list no longer matched the serialized invite. The test's intent — identifiers and an edge capability, no key material, no namespace secret — still holds; `link_expires_at` is a display-only RFC 3339 deadline. No API, schema, event-shape or authorization behaviour changes.
- Risk check: on `origin/main` `3440e71` the test fails deterministically (`left: ["edge_capability", "entitlement_id", "link_expires_at", "source_nodes", "space_id"]`, exit 100) and the whole file is 10/10 green with the change (exit 0). The allow-list still rejects a new key: adding an always-populated `String` field to `SpaceInvite` on a throwaway copy makes the test fail naming that key, and the field is not part of this change.
- Follow-up: none. The CI job-selection rules that skipped `heavy-suite` on the #379 merge are out of scope for this card.

## 2026-11-12 — docs(specs): advance conformance audit cursor past history rewrite

- Scope: `specs/conformance-audit.md`
- Why lightweight: spec/audit cursor update completing Story #330 AC1–AC5 — repairs the pre-rewrite cursor (`c3c95fa8d373`, rewritten to `07ef02f5061b` by #190 `git filter-repo`) and advances `Audited through:` to `eba657b838e2aea6ec10b8015de845ad14262158 (2026-11-12)` after running the full conformance checklist (`07ef02f5061b..eba657b838e2`) without re-reporting unchanged `CONFORM-003`
- Risk check: single-line cursor update in `specs/conformance-audit.md`; `check-spec-links.sh` and step-0 script verified
- Follow-up: none

## 2026-11-12 — docs(config): align README and AppConfig env-var tables with runtime defaults

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/config.rs`, `README.md`, `README.pl.md`.
- **Why lightweight:** Documentation-only alignment fixing drift between runtime configuration (`AppConfig::from_env` and `startup::stats_bind_hosts`) and the environment-variable / endpoint tables:
  1. `AppConfig` rustdoc table omitted `EVENT_STREAM_RETENTION_DAYS` (`90`), `COMPACTION_IDLE_THRESHOLD_SECS` (`120`), and `COMPACTION_INTERVAL_DAYS` (`30`).
  2. `README.md` and `README.pl.md` omitted `APPLY_BATCH_BYTE_BUDGET_MIB` (`256`), `PROVIDER_FAILURE_THRESHOLD` (`3`), and `GET /api/shares/{id}/available`, and still stated `BACKEND_STATS_HOST` defaulted to `127.0.0.1` (`0.0.0.0` in containers) instead of `127.0.0.1,::1` (`::` in containers, per `OPAUTH-007`).
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `CARGO_INCREMENTAL=0 cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `pnpm format:check`, and `pnpm check:spec-links`.

## 2026-11-12 — refactor(backend): spell the apply-batch budget in MiB

- Scope: `packages/backend/src/config.rs` (`APPLY_BATCH_BYTE_BUDGET_MB` → `APPLY_BATCH_BYTE_BUDGET_MIB`, its local `apply_batch_byte_budget_mb` binding, and the two `env_overrides`/`values_are_clamped` test fixtures), `specs/sync-reconciliation.md` (SYNC-010 names the variable).
- Why lightweight: a rename the owner asked for in review on #393 — the unit was always MiB (`* 1024 * 1024`), only the spelling said MB. No behaviour, no default, no new constant.
- Risk check: the variable is introduced by this PR and is not in any released config, so no compatibility alias is needed; `cargo fmt --check`, `cargo clippy --tests -D warnings`, the `config::` unit tests and `scripts/check-spec-links.sh` are clean on the branch.
- Follow-up: the `*_KB` test constants are renamed to `*_KIB` in `2026-11-12-memory-budget-kib-constants.md`, per the same review thread.

## 2026-11-12 — fix(backend): return contextual error instead of panicking on invalid BACKEND_STATS_PORT

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/lib.rs`, `packages/backend/src/startup.rs`, `specs/operator-auth.md` (`OPAUTH-007`).
- **Why lightweight:** Contained reliability fix replacing `.parse::<u16>().unwrap()` in `kinhive_backend::run()` (`packages/backend/src/lib.rs:115-118`) with `startup::parse_stats_port`, which defaults unset/blank `BACKEND_STATS_PORT` to `46815` and returns a descriptive `anyhow::Error` naming `BACKEND_STATS_PORT` on malformed or `0` values instead of panicking after opening Iroh/SQLite resources.
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `CARGO_INCREMENTAL=0 cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `CARGO_INCREMENTAL=0 pnpm test:backend:fast`, `pnpm format:check`, and `pnpm check:spec-links`.

## 2026-11-12 — docs(specs): wrap un-backticked repo and spec paths for path-rot and section gates

- **Author:** autonomous-maintenance-agent
- **Scope:** `specs/authorization.md`, `specs/ticket-lifecycle.md`.
- **Why lightweight:** Spec-only hygiene surfaced during the Story `#329` close-out (`#329#issuecomment-6823758734`). `scripts/check-spec-paths.sh` and `scripts/check-spec-links.sh` extract path and `§` section claims from Markdown code spans (`\`...\``); 15 inline references across `specs/authorization.md`and`specs/ticket-lifecycle.md` (`packages/backend/src/blob_auth.rs`, `packages/backend/tests/*.rs`, `specs/ticket-lifecycle.md`, `specs/authorization.md`) were written bare inside parentheses and bypassed both gates. Wrapping them in code spans puts all 15 claims under automated path-rot and section-heading verification.
- **Verification:** `pnpm format:check` and `pnpm check:spec-links`.

## 2026-11-12 — fix(backend): bound stream I/O and close-grace timeouts on custom ALPNs

- Scope: `packages/backend/src/protocol/entitlement_claim.rs`, `packages/backend/src/protocol/reshare_write.rs`, `packages/backend/tests/alpn_timeouts.rs`, `specs/endpoint-runtime.md`
- Why lightweight: targeted resource-bound bugfix adding `STREAM_IO_TIMEOUT` (`10 s`) and `CLOSE_GRACE` (`2 s`) plus explicit `conn.close(...)` on `/kinhive/entitlement-claim/1` and `/kinhive/reshare-write/1` so idle or stalled peers on unmanaged ALPNs cannot hold spawned accept tasks and QUIC connections open indefinitely
- Risk check: zero wire-format, HTTP API, or policy changes; legitimate single-exchange JSON requests complete in milliseconds after QUIC handshake
- Follow-up: none

## 2026-11-12 — fix(specs): give the stopped-share progress rule its own SYNC-014 ID

- Scope: `specs/sync-reconciliation.md` (§ "Sync Progress Reporting": `SYNC-012` → `SYNC-014`), `packages/backend/tests/memory_budget.rs` (the `/// Spec:` citation on `memory_budget_read_sync_progress_released_on_stop`).
- Why lightweight: a gate fix, not a behaviour change. #417 defined `SYNC-012` for the stopped-share progress rule while #411 had already used `SYNC-012` for the selective-sync statement, so `scripts/check-spec-ids.sh` reports the ID as defined twice and exits 1 on `main` (`6a9731b`); `scripts/check-spec-links.sh` inherits that failure. Renaming the later definition to the next free ID restores the gate without touching a word of either statement.
- Risk check: `bash scripts/check-spec-links.sh` exits 0 on the branch (`ID integrity clean`); the same script exits 1 on `origin/main` and 0 on `eba657b`, so the regression is #417's and this is its only cause. No code, no test body and no assertion changes — the diff is two lines.
- Follow-up: none. `SYNC-012` now means only the selective-sync statement; `SYNC-013` (provider demotion) and `SYNC-014` (progress release) are untouched.

## 2026-11-12 — test(backend): cover the fallback sweep in the expiry-cascade wait

- Scope: `packages/backend/tests/api_grants.rs` — the wait in `entitlement_expiry_cascades_grants_via_enforcement` now spans `config.auth_enforcement_interval + 5 s` instead of a fixed 5 s.
- Why lightweight: a test timing window only. No production code, no assertion semantics, no spec change.
- Risk check: the fixture never binds the entitlement, so the row projects as `expired` off its link clock and `next_entitlement_expiry` skips it — AUTH-013 deliberately leaves an unclaimed row to the fallback sweep (`specs/authorization.md` § Periodic Authorization Enforcement). The old 5 s window was shorter than the 10 s default sweep, so the test only passed when the loop happened to recompute its wake schedule inside the link's first second. That is why it was green in isolation (2.2 s) and red on `main f7d3c3a7` under full-suite contention. The window now derives from the configured interval, so it tracks the sweep instead of racing it.
- Follow-up: none.

## 2026-11-12 — refactor(fs): extract full_scan and incremental_scan into fs/scan.rs

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/fs/mod.rs`, `packages/backend/src/fs/scan.rs`, `packages/backend/src/fs/watcher.rs`, `packages/backend/src/fs/README.md`, `packages/backend/README.md` (Story `#325`, extraction 1 of 2).
- **Why lightweight:** Pure structural module extraction with no behaviour or public API change. Moves `CachedDir`, `ScanOutcome`, `apply_direct_file_cache_limits`, `full_scan`, `incremental_scan`, and the two cache-limit unit tests out of `fs/watcher.rs` (`1,301` -> `873` lines) into `fs/scan.rs` (`459` lines), adopting Shape 1 from `#325` (`WatcherManager`, `FileState`, `WatcherWriteCtx`, `normalize_relative_path_with_names`, and the doc-write helpers stay in `watcher.rs` and are imported by `scan.rs` as `pub(super)`).
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `CARGO_INCREMENTAL=0 cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `CARGO_INCREMENTAL=0 pnpm test:backend:fast`, `CARGO_INCREMENTAL=0 cargo nextest run --manifest-path packages/backend/Cargo.toml --test polling_alias_scan --test notify_latency --test read_only_source --test api_shares --test api_share_removal --test-threads 2`, `pnpm format:check`, and `pnpm check:spec-links`.

## 2026-11-12 — fix(backend): detect same-size .kinhiveignore rewrites within one mtime tick

- Scope: `packages/backend/src/fs/ignore_patterns.rs`
- Why lightweight: root-cause bugfix in `IgnoreMatcher::refresh` where `(mtime, len)` stamp skipped same-size `.kinhiveignore` rewrites occurring within a single kernel `mtime` tick (~4 ms on ext4), causing missed rule updates (`WATCH-002`) and intermittent failures in `refresh_picks_up_rule_changes`
- Risk check: internal change-detection cache inside `IgnoreMatcher` using `iroh_blobs::Hash::new` (BLAKE3); no external API, Cargo dependency, or schema changes
- Follow-up: none

## 2026-11-12 — docs(spdd): define `In Progress` as an evidence-held lease

- Scope: `AGENTS.md` (SPDD section, three lines after the `needs:decision` rule), `docs/spdd-workflow-reference.md` § "Story states and transitions" (new subsection `In Progress` is a lease, not a bookmark).
- Why lightweight: process documentation only. The state table already listed `In Progress`; nothing said who sets it, when it is cleared, or what happens to a claim nobody carded, so the label was used for long-running stories and skipped for everything carded by the queue. No code, schema, API or behaviour change.
- Risk check: the only consumers of this text are humans and the queue drainer's prompt (which lives outside the repo, in `<data-dir>/cron/jobs.json`, and was updated in the same change). No test or build reads `AGENTS.md`; `prettier --check` is the only gate that applies to these two files.
- Follow-up: the drainer gate (`<data-dir>/scripts/queue-drainer.py`) implements the lease — `LEASE` output, `LEASE_HOURS = 48`, initiatives exempt — and is covered by `<data-dir>/scripts/tests/test-tracker-drainer-lease.py`. Both live in a private repo, not here.

## 2026-11-12 — fix(backend): stat tracked on-disk path for aliased files in incremental_scan

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/fs/watcher.rs`, `packages/backend/tests/polling_alias_scan.rs` (`DOC-KEY-012`).
- **Why lightweight:** Contained bugfix on the polling watcher path (`incremental_scan`). In Phase 1, `normalize_relative_path_with_names` reverse-maps collision-aliased files and directories (`a\u{F000} (case conflict 1).txt` -> `a.txt`, `Docs\u{F000} (case conflict 1)/note.txt` -> `docs/note.txt`) into `current_files` and `CachedDir::direct_files`. When a file is modified in place without changing its parent directory's `mtime`, Phase 1 hits the `CachedDir` short-circuit and Phase 2 stats `current_files` to catch content-only modifications — but constructed `let full_path = root_path.join(&rel_path)` from the reverse-mapped wire key instead of the on-disk alias path. `metadata` silently returned `Err(NotFound)` (or statted the wrong sibling on case-sensitive roots), dropping in-place edits to aliased files and directories. Storing `full_path: PathBuf` in `FileState` and statting that path in Phase 2 resolves the defect cleanly without touching `specs/sync-reconciliation.md` (currently modified in open PR `#429`).
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `CARGO_INCREMENTAL=0 cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `CARGO_INCREMENTAL=0 cargo nextest run --manifest-path packages/backend/Cargo.toml --lib`, `CARGO_INCREMENTAL=0 cargo nextest run --manifest-path packages/backend/Cargo.toml --test polling_alias_scan --test notify_latency`, `pnpm format:check`, and `pnpm check:spec-links`.

## 2026-11-12 — docs(joiner): document selective sync in the joiner quickstart

- **Author:** autonomous-maintenance-agent
- **Scope:** `docs/12-joiner-quickstart.md`, `docs/12-joiner-quickstart.pl.md` (Story `#410`).
- **Why lightweight:** Documentation-only addition of the "Selective sync" / "Synchronizacja selektywna" section to the joiner quickstart and its Polish sibling, derived directly from the merged selective-sync implementation (`packages/backend/src/fs/ignore_patterns.rs`, `packages/backend/src/services/share_service.rs`, `packages/backend/src/reconciler/engine.rs`, `packages/backend/src/sync/disk_space.rs`, `packages/backend/src/sync/name_policy.rs`, and `packages/backend/src/handlers/shares.rs`).
- **Verification:** `pnpm format:check` and `pnpm check:spec-links`.

## 2026-11-12 — test(backend): spell the memory budgets in KiB

- Scope: `packages/backend/tests/memory_budget.rs` (every `*_KB` budget constant → `*_KIB`, the `growth_kb` locals and the assertion messages), `packages/backend/tests/common/rss.rs` (`rss_kb`/`budget_kb`/`growth_limit_kb`/`read_vm_rss_kb` → `*_kib`, unit strings in the panic reports), `docs/07-testing-strategy.md` (names the `*_BUDGET_KB` / `*_GROWTH_KB` constants), `spdd/prompt/GH-390-…` (the story prompt cites two of them).
- Why lightweight: a rename the owner asked for in review on #393 — the values are `n * 1024`, so the unit was always KiB and only the spelling said KB. No value, no threshold and no assertion changes.
- Risk check: `cargo check --tests`, `cargo clippy --tests -D warnings`, `cargo fmt --check` and `scripts/check-spec-links.sh` are clean on the branch. The measured growth stays two orders of magnitude below every ceiling, so the renames cannot move a verdict.
- Follow-up: none. `/proc/self/status` reports `VmRSS` in kB, which is KiB — `read_vm_rss_kib` now says so.

## 2026-11-12 — fix(backend): prune departed peers from AuthHook connection registry

- Scope: `packages/backend/src/auth.rs`, `packages/backend/tests/auth_hook.rs`, `specs/authorization.md`
- Why lightweight: targeted memory-bound bugfix in `AuthHook::track_connection` and `AuthHook::live_connections` where departed ephemeral `EndpointId`s in default `AuthMode::Open` left dead/empty `HashMap` entries in `AuthHook::connections` for the lifetime of the process
- Risk check: internal `WeakConnectionHandle` bookkeeping inside `AuthHook`; no API, wire, or policy changes
- Follow-up: none

## 2026-11-12 — fix(backend): enforce rename source containment and drop old mirror_state row

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/sync/apply.rs`, `packages/backend/src/services/share_service.rs`, `packages/backend/tests/mirror_reconciliation.rs`, `specs/sync-reconciliation.md` (`DOC-KEY-006`, `DOC-KEY-007`).
- **Why lightweight:** Contained bugfix closing three defects in `ReconciliationAction::Rename` execution and projection persistence under `DOC-KEY-006` and `DOC-KEY-007`:
  1. `apply_action` used `if root.rename(&from_local, &to_local).is_err()`, swallowing `ContainmentError::SymlinkRefused` / `EscapesRoot` on `from_local`, writing/overwriting `to_local` via the fallback `write_content(..., WriteMode::Replace)`, and only then failing on `root.remove_file(&from_local)?` — reporting `NotMaterialized` while leaving `to_local` clobbered on disk.
  2. When `from_local` (or its parent directory) was already absent on disk (`ErrorKind::NotFound`), the write-then-delete fallback wrote `to_local` and then failed on `root.remove_file(&from_local)?` with `ErrorKind::NotFound` instead of converging as `Success` like `ReconciliationAction::Delete`.
  3. `FsApplyResultKind::Success` did not carry `renamed_from`, so `share_service.rs` upserted `to_path` into `mirror_entries` without calling `delete_entry` on `from_path`, leaving a stale `Mirrored` row for `from_path` that inflated projection state and caused false `Rename` plans when another file later shared the same `content_hash`.
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `pnpm test:backend:fast`, `cargo nextest run --manifest-path packages/backend/Cargo.toml --test mirror_reconciliation --test selective_sync`, `pnpm format:check`, and `pnpm check:spec-links`.

## 2026-11-12 — test(backend): cover the empty-file put on the re-share write path

- Scope: packages/backend/tests/reshare_write_forward.rs
- Why lightweight: Test-only addition closing the one gap the #413 review left open. `stage_content` returns `Ok(0)` for a `Complete { size: 0 }` blob and `BlobSource::new(..., 0)` feeds `write_atomic_from_chunks` zero bytes, which asserts `written == expected_len` as `0 == 0` — so the behaviour was believed correct but no test put an empty file through the re-share path. The new test proves it: a zero-byte `put` over an existing non-empty file truncates it to zero bytes on the receiver. No production code changes.
- Risk check: The test exercises the existing path end to end through two live peers; it asserts the receiver's file length reaches 0 within a bounded wait and fails loudly otherwise. It passed against the unchanged branch head, so it documents current behaviour rather than demanding new behaviour.
- Follow-up: none.

## 2026-11-12 — fix(backend): enforce SafeRoot containment and stream blobs on reshare writes

- Scope: `packages/backend/src/services/reshare_service.rs`, `packages/backend/tests/reshare_write_forward.rs`, `specs/authorization.md`
- Why lightweight: targeted root-cause security and memory-bound bugfix in `apply_downstream_write` and `propagate_upstream_write` aligning downstream write-forward with existing `SafeRoot` (`DOC-KEY-006`/`DOC-KEY-007`) and `BlobSource` (`SYNC-010`) primitives
- Risk check: no new domain concepts, routes, or wire formats; reuses existing handle-bound `SafeRoot`, `NameMapIndex`, `BlobSource`, and `doc.set_hash`
- Follow-up: none — `specs/authorization.md` (`AUTH-035`) and integration tests updated in the same commit

## 2026-11-12 — fix(backend): resolve wire paths through name-map walk on write-forward and conflict paths

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/sync/name_map.rs`, `packages/backend/src/sync/mod.rs`, `packages/backend/src/store/mirror_state/mod.rs`, `packages/backend/src/services/reshare_service.rs`, `packages/backend/src/services/share_service.rs`, `packages/backend/tests/reshare_write_forward.rs`, `packages/backend/tests/api_conflicts.rs`, `specs/sync-reconciliation.md` (Story `#426`, `DOC-KEY-010`).
- **Why lightweight:** Contained bugfix for Story `#426` aligning `apply_downstream_write` (`reshare_service.rs`) and `resolve_conflict` (`share_service.rs`) with the segment-by-segment `resolve_wire_path` walk already used by `sync::apply`. Both call sites previously called `NameMapIndex::local_path_for`, which only performs an exact whole-path lookup and drops recorded parent-directory collision aliases (`docs` -> `docs\u{F000} (case conflict 1)`), causing `put` / `KeepRemote` to write outside the aliased directory (or fail with `NotFound` when parent creation was missing) and `delete` to miss the aliased file. Caches per-share `LocalNamePolicy` on `MirrorStateStore` (invalidated on `upsert_read_mirror_root` and `purge_share`), persists newly invented `resolved.entries` in `name_map`, ensures parent directories exist on write-forward `Put`, and documents the exact-match limitation on `local_path_for`.
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `CARGO_INCREMENTAL=0 cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `CARGO_INCREMENTAL=0 pnpm test:backend:fast`, `CARGO_INCREMENTAL=0 cargo nextest run --manifest-path packages/backend/Cargo.toml --test reshare_write_forward --test api_conflicts --test api_compat --test-threads 2`, `pnpm check:openapi:generated`, `pnpm format:check`, and `pnpm check:spec-links`.

## 2026-11-12 — docs(specs): finish TRUST-003 and TRUST-005 announce retirement

- Scope: `specs/authorization.md`
- Why lightweight: spec-only amendment completing the remaining two lines of Story #305 (`TRUST-003` two capability flags instead of three; `TRUST-005` drop removed `FETCH-003`/announcements reference)
- Risk check: documentation-only alignment with `TrustCaps { can_discover, can_sync_from }` already shipped in PR #310 (`3cb4bb7`)
- Follow-up: none

## 2026-11-12 — test(sync): cover the selection file's reserved-name path on a write share

- Scope: `packages/backend/src/sync/name_policy.rs` (`the_selection_file_is_reserved_at_the_root_only`), `packages/backend/src/fs/watcher.rs` (`the_selection_file_is_never_published_from_a_share_root`), `specs/sync-reconciliation.md` and `specs/watcher-behavior.md` (the two new names added to the enforcing-test lists).
- Why lightweight: test-only coverage of a rule the same branch already implements — DOC-KEY-012's reserved local-only names now include `.kinhive-select`, and the publish path consults it. No production code changes.
- Risk check: both tests pass in isolation (0.03 s); `cargo clippy --tests -D warnings`, `cargo fmt --check` and `scripts/check-spec-links.sh` are clean, so the added names cannot break the ID gate.
- Follow-up: none.

## 2026-11-12 — fix(sync): drop the retired exclusion grammar from the selection docs and report the missing-file selection

- **Author:** autonomous-maintenance-agent
- **Scope:** `docs/12-joiner-quickstart.md`, `docs/12-joiner-quickstart.pl.md`, `packages/backend/src/handlers/selection.rs`, `packages/backend/tests/selection_api.rs`, `packages/backend/src/api_types.rs`, `specs/sync-reconciliation.md` (SYNC-012, SYNC-016).
- **Why lightweight:** Documentation and API-reporting follow-up to the merged selection work (`#411`, `#438`), no new business logic. The joiner quickstart still described the retired gitignore exclusion grammar (subtree pruning, `!pattern` negation, the `*` + `!projects/**` opt-in example) after the file became an inclusion list, so a joiner following it wrote a file the parser rejects and downloaded nothing. The same pass fixes the API: `describe()` treated a missing selection file as an empty one, so `GET /api/shares/{id}/selection` answered `selectedPaths: 0` on a Space the cycle mirrors whole. `read_selection_text` now returns `Option<String>` and `describe` reports every manifest path as selected when there is no file. The method was needed by the close-out of #432, which also removed the Canvas that ordered a version marker and a compatibility evaluator for a format that never shipped.
- **Verification:** `cargo fmt --check`, `cargo clippy --tests -D warnings`, `cargo nextest run --test selection_api --test selective_sync`, `pnpm check:spec-links`, `pnpm check:openapi:generated`.

## 2026-11-12 — fix(backend): apply the same content-addressed freshness to the selection file

- Scope: `packages/backend/src/fs/ignore_patterns.rs`
- Why lightweight: same-class root-cause bugfix in `SelectionMatcher::refresh`, the sibling of the matcher this branch already fixes — `(mtime, len)` skipped a same-size `.kinhive-select` rewrite inside one kernel `mtime` tick, so a selection change silently failed to re-plan (`WATCH-010`, `SYNC-012`)
- Risk check: internal change-detection cache only, using the same `iroh_blobs::Hash::new` (BLAKE3) digest the branch introduced for `.kinhiveignore`; no external API, Cargo dependency, or schema changes
- Follow-up: none

## 2026-11-12 — docs(spdd): settle the symlink open question in the cross-OS path analysis

- Scope: spdd/analysis/GGQPA-XXX-202610250035-[Analysis]-cross-os-path-policy.md
- Why lightweight: Documentation-only amendment recording an owner decision. Open question 1 of the analysis ("follow symlinks that point inside the root, or refuse them all") is answered: refuse them all, and the answer now carries its reasoning. The threat-matrix row that still framed the item as an open product decision is updated to match. No code, spec statement, API contract or test changes.
- Risk check: The analysis is a design record, not an enforced contract; the behaviour it now describes is already what DOC-KEY-006 and `sync::safe_root` implement, so the document moves toward the code rather than away from it. No normative rule id was added, renamed or renumbered, so no bound test citation moves.
- Follow-up: none. Replicating a symlink as its own wire entry — the alternative the decision names — is a separate story if it is ever wanted, and is explicitly out of scope for Story 71.

## 2026-11-12 — refactor(sync): split sync/apply.rs into outcome, dispatch, write and tests submodules

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/sync/apply.rs`, `packages/backend/src/sync/apply/{outcome,dispatch,write,tests}.rs`, `packages/backend/src/sync/README.md` (Story `#325`, extraction 2 of 2).
- **Why lightweight:** Pure structural module split with zero public API or runtime behaviour change. Splits `packages/backend/src/sync/apply.rs` (`1,171` lines) into the batch driver (`apply.rs`, `140` lines) plus four cohesive submodules under `packages/backend/src/sync/apply/` (`outcome.rs` `97` lines, `dispatch.rs` `138` lines, `write.rs` `108` lines, `tests.rs` `734` lines) as specified in `#325` Scope 2 (`sync/apply/outcome.rs` preferred over creating a misnamed `sync/conflict.rs`). Keeping `apply.rs` as the Rust module root preserves `packages/backend/src/sync/apply.rs` for `check-spec-paths.sh` and `sync::apply::tests` for `DOC-KEY-*` / `SYNC-*` spec citations.
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `CARGO_INCREMENTAL=0 cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `CARGO_INCREMENTAL=0 pnpm test:backend:fast`, `CARGO_INCREMENTAL=0 cargo nextest run --manifest-path packages/backend/Cargo.toml --test mirror_reconciliation --test selective_sync --test api_compat --test api_conflicts --test disk_preflight --test-threads 2`, `pnpm format:check`, and `pnpm check:spec-links`.

## 2026-11-12 — test(sync): name a hash no peer holds for the unfetchable-blob case

- Scope: `packages/backend/tests/mirror_cycle_fetch_failure.rs` (the orphan blob's `ingest_blob` → `Hash::new` plus `doc.set_hash`, and the comment that explains why the blob is unfetchable).
- Why lightweight: a test-fixture correction inside the story's own branch — the fixture's premise ("no registered provider ⇒ unfetchable") is exactly what SYNC-013's first-fetch fallback invalidates, so the file stopped exercising a fetch failure at all.
- Risk check: the test passes again in isolation (0.31 s) and the full suite is green at 656/656 with 18 skipped; no production code changes, so nothing else can move.
- Follow-up: none. The production change that invalidated the premise is covered by `packages/backend/tests/selective_sync.rs::a_missing_blob_demotes_one_hash_not_the_provider`.

## 2026-11-12 — fix(web): spell the byte formatter's binary units as KiB/MiB/GiB

- Scope: `packages/web/src/client/utils/formatters.mts` (the `sizes` table), `packages/web/src/client/utils/formatters.test.mts` (test names and expected strings), `specs/web-infrastructure.md` § "Byte Formatter", `docs/07-testing-strategy.md` (three RSS budget lines), `docs/10-deployment.md` (one stack-footprint line).
- Why lightweight: the tail of the owner's #393 review ask ("let's make all Units correct in the project"). `formatBytes` divides by 1024, so the labels it printed were binary units under decimal names. No value, threshold or control flow changes.
- Risk check: the only consumer of `formatBytes` is its own test file — `shortId` is what the components import — so no rendered surface changes. `vitest run src/client/utils/formatters.test.mts` is 4/4 green, `prettier --check` is clean on all five files, and `scripts/check-spec-links.sh` passes (the edited spec heading is unchanged, only its bullet text).
- Follow-up: none. `docs/10-deployment.md` keeps "1 GB RAM" for the VPS spec, where the provider's advertised decimal unit is the honest one.

## 2026-11-12 — fix(web): bound proxied /api bodies, preserve raw bytes, and sanitize 502s

- Scope: `packages/web/src/server.mts`, `packages/web/src/server.test.mts`, `specs/web-infrastructure.md`
- Why lightweight: targeted root-cause security, framing, and memory-bound bugfix in `packages/web/src/server.mts` (unbounded `body += chunk` UTF-8 string concatenation + hop-by-hop `Content-Length` desync hang on non-UTF-8 bytes + internal error leakage in `502` responses)
- Risk check: confined to the Node HTTP `/api` proxy handler; 2 MiB body cap matches axum's `Json` extractor ceiling; identity/auth headers continue to forward verbatim per `DELEGAUTH-001`
- Follow-up: none — `specs/web-infrastructure.md` (`WEBPROXY-003`, `WEBPROXY-004`) and integration tests updated in the same commit

## 2026-11-12 — fix(web): destroy downstream response on mid-stream upstream proxy abort

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/web/src/server.mts`, `packages/web/src/server.test.mts`, `specs/web-infrastructure.md` (`WEBPROXY-004`).
- **Why lightweight:** Contained follow-up bugfix to `WEBPROXY-004` (`#414`). In `createWebServer`, when an upstream backend sends response headers (`Content-Length`) and then aborts mid-body while `reader.read()` is streaming chunks into `res.write(value)`, the `catch` block executes after `res.writeHead(response.status, headers)` has already committed headers (`res.headersSent === true`). Calling `res.writeHead(502, ...)` threw `ERR_HTTP_HEADERS_SENT` inside the unawaited `async` `http.createServer` listener — emitting an `unhandledRejection` (fatal under `--unhandled-rejections=strict`) and leaving the downstream client socket hanging open waiting for the remaining `Content-Length` bytes. Guarding `catch` with `if (res.headersSent) { res.destroy(); }` cleanly aborts the truncated downstream response without an unhandled rejection.
- **Verification:** `pnpm --filter @kinhive/web test:integration`, `pnpm test:frontend:unit`, `pnpm lint`, `pnpm format:check`, `pnpm build:web`, and `pnpm check:spec-links`.

## 2026-11-13 — test(backend): bind the diagnostics bundle cap at its boundary

- Scope: `packages/backend/src/handlers/diagnostics.rs` (the size check is extracted into `enforce_bundle_cap(archive, cap)` and covered by two unit tests), `specs/api-surface.md` (DIAG-001 gains the measured worst case and names the new bound tests).
- Why lightweight: the guard already shipped with #437 and its behaviour is unchanged — the same comparison, the same `413`, the same message. The change moves the check behind a seam so a test can exercise it, and corrects a spec clause that claimed a bound test it did not have. No new endpoint, dependency, protocol or configuration.
- Risk check: `cargo nextest run --lib -E 'test(bundle_)'` green; the new test asserts `cap - 1` and `cap` pass, `cap + 1` answers `413`, and the body names both the observed size and the cap. The endpoint path is unchanged apart from calling the extracted function, and the existing `api_diagnostics` suite still covers the response shape.
- Follow-up: none — the 8 MiB constant and the ring caps stay as they are.

## 2026-11-13 — fix(deploy): report connectionPath as advisory in the deploy gate

- Scope: `scripts/deploy-gate.sh` (the `connectionpath` verdict extracted into `connectionpath_verdict` and a `--connectionpath-verdict` mode), `scripts/tests/deploy-gate-connectionpath.test.sh` (new), `package.json` (`test:scripts`, wired into `test:ci`), `docs/10-deployment.md` § Deployment gate, `docs/07-testing-strategy.md`.
- Why lightweight: root-cause bugfix with a measured transcript — the gate failed a healthy host on an advisory field and aborted the play before the release record was written (#459). No application runtime, API or specification behaviour changes.
- Risk check: `bash scripts/tests/deploy-gate-connectionpath.test.sh` passes all 6 assertions (unknown beside direct → WARN, direct → PASS, relay-only → WARN, empty → SKIP, `syncState=error` → exit 1, non-JSON → exit 1); `pnpm test:scripts` runs every `scripts/tests/*.test.sh` harness and exits 0; `bash -n scripts/deploy-gate.sh` is clean. The gate keeps its read-only shape: no new docker or API call, and the verdict is computed from the same `GET /api/peers` body.
- Follow-up: the live half of the contract (a deploy against an idle peer completing and recording its release) belongs to the VERIFY card — this change ships the tooling and the docs only.

## 2026-11-13 — fix(web): surface a failed folder read and refresh the peer list after a revoke

- Scope: `packages/web/src/client/home/homeSummaryStore.tsrx` (`sharesError` and `peersError` tracks, `applyPeers`, `refreshPeers`), `packages/web/src/client/App.tsrx` (banner precedence, revoke handler), `packages/web/src/client/testUtils/HomeSummaryProbe.tsrx` (probe fields), `packages/web/src/client/home/homeSummaryStore.test.mts` (5 tests), `specs/ui-components.md` (`ERRSURF-001`, `PEERTAB-001`).
- Why lightweight: root-cause bugfix in the existing state layer with no new endpoint, no new dependency and no protocol change. Both failures were reproduced on a bundle built from `b4e71a5` and traced to a missing error track and a mutation refreshing the wrong list; the fix adds the track and the re-read, it does not reshape the store.
- Risk check: `pnpm test:e2e:quick` is 15/15 green (was 2 failed / 13 passed), `pnpm --filter @kinhive/web test:unit` is 387/387 (382 before, +5 new), `pnpm build:web` exits 0, `pnpm lint` exits 0, `pnpm check:spec-links` exits 0 with 177/182 IDs cited and 0 findings. The new statements carry bound tests, so the spec gate can see them. No poll interval or request-budget change: `applyPeers` is the same read the fast tick already made.
- Follow-up: none. The two e2e tests were correct as written — the product was wrong, so no test expectation changed.

## 2026-11-13 — fix(web): carry the build stamp in the OverviewTab node fixture

- Scope: `packages/web/src/client/components/__tests__/OverviewTab.test.mts` (the `mockNodeInfo` fixture gains `build: { version, commit }`).
- Why lightweight: test-only fixture repair for a type regression — `NodeInfoResponse` gained a required `build` field with the diagnostics build stamp (#437, PR #468), and the OverviewTab fixture was the one `satisfies NodeInfo` literal left without it. No runtime, API or specification behaviour changes.
- Risk check: `pnpm --filter @kinhive/web exec tsrx-tsc --noEmit` exits 0 (was 16 × TS1360/TS2741 on `OverviewTab.test.mts`), `pnpm --filter @kinhive/web exec vitest run src/client/components/__tests__/OverviewTab.test.mts` passes 20/20. The fixture value matches the `dev` sentinel the backend reports for a build compiled without `KINHIVE_BUILD_SHA`.
- Follow-up: none — the other fixtures (`AppHeader.test.mts`, `api-response-validation.test.mts`, `homeSummaryStore.test.mts`) already carry `build`.

## 2026-11-13 — docs(specs): add the personas spec and name a participant a device

- Scope: `specs/personas.md` (new), `packages/web/src/client/i18n/pl.mts`, `packages/web/src/client/i18n/en.mts`, `.github/instructions/web.instructions.md`, `README.md`.
- Why lightweight: the new spec records audience and naming rules only — no `*-NNN` IDs, no bound tests, no behaviour change. The i18n edit renames one label (`peers.person`: Osoba → Urządzenie, Person → Device) because the backend identity is a node, not a person; the existing unit test reads the label through `t()`, so it stays green without edits.
- Verification: `bash scripts/check-spec-ids.sh` → 140 normative statements, all with IDs, 0 findings; `SharePeerList.test.mts` 3/3 pass; `pnpm check:spec-links` and Prettier run in CI.
- Follow-up: the remaining persona work (tiering of individual features, the attention-queue thresholds as behaviour) belongs to the home-page card, not here.

## 2026-11-13 — fix(spec): make the spec-ID citation gate deterministic

- Scope: `scripts/check-spec-ids.sh` (both `... | grep -qx` membership tests replaced with associative-array lookups; the `grep -oE | awk` citation index replaced with one deterministic awk pass; new `--self-test`), `spdd/review/waivers/2026-11-13-spec-ids-determinism.md`.
- Why lightweight: root-cause bugfix in a repo-internal gate script with a measured transcript — the gate reported a cited ID as uncited at random and failed CI (#473). No application runtime, API, specification or finding semantics change.
- Risk check: `bash scripts/check-spec-ids.sh` is byte-identical across 40 consecutive runs (`180 IDs: 175 cited by tests, 5 not met, 0 finding(s) above.`); the citation index is byte-identical to the old pipeline's 438 refs, so no finding moves. `--self-test` passes and is non-vacuous (it fails against three seeded regressions: the original `grep -oE`/stale-`loc` pair, a naive boundary-less ID scan, and a `loc` that survives across records). `pnpm check:spec-links` is green 10/10 on `main` and 10/10 on a branch that adds an ID with its citation (181 IDs, 176 cited). Semantics preserved: a duplicate ID, an uncited ID and a dangling citation each still exit 1, and deleting the only citation of an ID in a scratch copy still fails and names it. `bash -n` is clean.
- Follow-up: `scripts/check-spec-links.sh:140` has the same `producer | grep -Fxq` shape under `set -euo pipefail`, but its producer is 1.2 KB against a 64 KB pipe buffer — measured 0/2000 failures, so it is left alone. Revisit only if that heading set ever grows past the buffer.

## 2026-11-13 — fix(e2e): carry the build stamp in the ui-smoke nodeInfo fixture

- Scope: `packages/web/e2e/ui-smoke.spec.mts` (the `NODE_INFO` fixture gains `build: { version: "0.1.0", commit: "dev" }`).
- Why lightweight: test-only fixture repair for a schema regression — `NodeInfoResponse` gained a required `build` field with the diagnostics build stamp (#437, PR #468), and this fixture was the last `mockedPayload("nodeInfo", …)` payload without it. `mockedPayload` parses every fixture against `openapi.zod.mts`, so the drift threw inside the mock guard and the drawer scenario timed out before the app shell mounted. No runtime, API or specification behaviour changes.
- Risk check: the `--grep "drawer opens and navigates while the app is still checking"` run goes from `1 failed / 1 skipped` (exit 1, `mock for /api/nodeInfo does not match the generated schema: build: Invalid input: expected object, received undefined`) to `1 passed / 1 skipped` (exit 0); the full `ui-smoke` suite reports 64 passed / 12 skipped / 0 failed (exit 0) against the baseline 63 passed / 12 skipped / 1 failed. The fixture value matches the `dev` sentinel the backend reports for a build compiled without `KINHIVE_BUILD_SHA` (`packages/backend/src/build_info.rs`), confirmed against a live node's `/api/nodeInfo`.
- Follow-up: none — every other `mockedPayload` call site already carries the stamp.

## 2026-11-14 — fix(watcher): re-baseline the Space on a directory event

- Scope: `packages/backend/src/fs/notify_adapter.rs` (`FileChange::is_dir`, decided by stat'ing the path at flush time), `packages/backend/src/fs/watcher.rs` (a directory event runs `full_scan` instead of ingesting one path), `packages/backend/tests/api_shares.rs` (`a_directory_moved_in_with_contents_is_published`), `tests/e2e/test_search_ui.helpers.ts` (`waitForPublishedPath`), `tests/e2e/test_search_ui.spec.ts` and `tests/e2e/test_search_ui.compose.spec.ts` (the fixed `sleep(3_500)` replaced with a wait for the manifest row), `specs/watcher-behavior.md` (WATCH-011), this entry.
- Why lightweight: root-cause bugfix with a measured transcript — the e2e test failed on `main` ([run 43556491744](https://github.com/kinhive/kinhive/actions/runs/43556491744)) waiting 45 s for a file the owner never published. No API, data format or authorization semantics change; the watcher keeps its existing contract and gains the subtree case it was silently dropping.
- Risk check: the fix is scoped to the notify path's event loop and adds no new state. `is_dir` is read from the filesystem when the debounce window closes, so it is correct for a rename (which carries no "folder" kind) and `false` for a path that no longer exists. A directory event now costs one `full_scan` of the Space instead of one `ingest_single_path`; that is the same work the ignore-file branch already does, and a scan is what makes the subtree visible. Verified: `a_directory_moved_in_with_contents_is_published` fails on `main` (`condition not met within 10s`) and passes with the fix; `api_shares`, `notify_latency`, `polling_alias_scan`, `read_only_source`, `api_share_removal`, `mirror_reconciliation` — 38/38 pass; `cargo clippy --all-targets -D warnings` clean; `cargo fmt --check` and `prettier --check` clean; `eslint tests/e2e/` clean.
- Follow-up: the polling fallback already converges on the same shape (`incremental_scan` re-reads a directory whose mtime changed), so no change was needed there. A directory event still costs a full tree walk; if a Space with a very large tree ever shows up in a profile, the next step is a subtree-scoped scan rather than the whole root.

## 2026-11-15 — docs(deploy): correct the live direct-path measurement method and record the gate

- Scope: `docs/10-deployment.md` § "Live direct-path gate", `specs/deployment-security.md` LIVEGATE-001, this entry.
- Why lightweight: docs-only correction of a measurement procedure that was wrong for the shipped topology, plus recording the result of running it. No code, compose file, API or rendered-output byte changes.
- Risk check: the old text told the operator to read the Iroh UDP counters without naming a chain. Measured on both deployed hosts: a per-source `ACCEPT` rule in `INPUT` reported `0 packets, 0 bytes` across a 250 MB direct transfer, because the published UDP port is DNATed in `nat/PREROUTING` and the traffic traverses `FORWARD`/`DOCKER-USER`. The same rules in `DOCKER-USER` reported the transfer. Following the old text on a healthy deployment would have read as relay-only and selected the host-networking fallback. The corrected text names the chain, states that one transfer only exercises the family the path uses, and gives the IPv4-forcing round. LIVEGATE-001 moves `Not met` → `Met` on the measured counters.
- Follow-up: none. The story's own card records the counters; the issue moves `state:partial` → `state:implemented` with `verify:live`.

## 2026-11-15 — chore(identity): drop the retired project name from live docs and templates

- Scope: `.devcontainer/README.md` (the EACCES example and the manual `chown` recovery line), `infra/roles/kinhive/templates/env.j2` and `infra/roles/proxy/templates/Caddyfile.j2` (first-line `# Managed by Ansible (…)` header), this entry.
- Why lightweight: text-only correction of a product name left behind by the rename. Four lines change and no code, compose file, spec, API or rendered-output byte changes: both templates render identically to `origin/main` apart from the header comment (verified by rendering the old and new source with the same context and diffing line by line).
- Risk check: `git grep -in 'kinhive\|kinhive\|shinv1' -- .devcontainer/ infra/` exits 1 (no matches) and `prettier --check .devcontainer/README.md` exits 0. The devcontainer volumes are already `kinhive-*`, so `/workspaces/kinhive/...` is the path the example describes. Historical references stay untouched by design: `AGENTS.md` keeps the legacy name searchable, `kinhive-review-2026-10` is an external audit identifier, and the `spdd/` artifacts are dated citations.
- Follow-up: none. The issue moves to `state:implemented` with `verify:tooling`; a Verify card owns `state:done`.

## 2026-11-15 — docs(synology): rewrite the NAS runbook against the measured hardware

- Scope: `docs/11-synology-deployment.md` (networking shape, data-volume discovery, docker invocation, registry-login prerequisite, `WEB_HOST` per shape, TLS postures, the non-root paragraph, the verification checklist, Route A vs Route B), this entry.
- Why lightweight: docs-only rewrite of one guide from a recorded verification verdict. No code, Dockerfile, compose file, spec or API change; the runbook's claims are re-anchored to what the hardware was measured doing instead of what DSM was expected to do.
- Risk check: the only executable artifacts touched are prose and a compose block a reader copies. `prettier --check` and `bash scripts/check-spec-links.sh` both exit 0; the two spec references the guide keeps (`specs/watcher-behavior.md` § "Read-Only Source Roots", `specs/operator-auth.md` § "Network Binding") resolve to real headings. Every command in the checklist was executed on the NAS while writing the guide. No infrastructure identifiers: the guide uses `<volume>`, `<nas>`, `<user>`, `<github-user>` placeholders and only compose-default ports.
- Follow-up: the backend and web images still run as uid 0 (no `USER` in either Dockerfile); the guide states that as fact. Making the images non-root is a product change and stays out of this card. Route A (the `Container Manager` project UI) remains unverified on this box.

## Compose-e2e rig test expects the per-peer init services

### Scope

`packages/web/src/deployment-topology.test.mts` — the `builds the dev flavor in the compose-e2e rig` case. It now expects the two `peer-*-data-init` services the compose rig gained, and asserts `target: runtime-dev` on the four services that build from a Dockerfile rather than on every block.

### Why lightweight

The test, not the behaviour, was wrong: `docker-compose.yml` grew a one-shot init service per peer to hand the volume to the non-root backend uid, and the unit suite has been red on `main` since that merge. No product logic, no API, no spec statement changes — CONTAINER-002 already says "all four services" build the dev flavor.

### Risk check

The guarantee is preserved rather than weakened: the four building services are enumerated explicitly, so a fifth service that builds without the dev target still fails the case, and the service list still pins the rig's shape.

### Follow-up

None. A future rig service that builds from a Dockerfile is added to the expected list.

## 2026-11-16 — docs(specs) + feat(web): state the revocation boundary and pin it (#503)

- Scope: `specs/authorization.md` (new § "Revocation Boundary" carrying AUTH-042, one cross-reference in § "Peer Revocation" and one in § "Per-Share Peer Revocation", Contents entry), `specs/invariants.md` (regenerated row), `packages/web/src/client/components/RevokeScopeNote.tsrx` (new) rendered from `SharePeerList`, `PeersTab` and `ShareTicketsPanel`, `en.mts` / `pl.mts` (`people.revokeScope`), `packages/backend/tests/revocation_transport.rs` (one new test).
- Why lightweight: no product behaviour changes. AUTH-042 states what the shipped gates already do (`git diff origin/main -- packages/backend/src/protocol packages/backend/src/startup.rs` is empty; there is no trust event on any wire path and no denial channel to add), the UI change is one sentence beside an existing control, and the test pins the current outcome — a refused fetch recorded as `ContentFetchFailed` plus a surviving trust row on the revoked side — so a future change that silently makes revocation bilateral fails it. There is no new module, API shape or reconciliation logic to analyse, and the target-protocol answer is already decided in the issue.
- Review follow-up: owner review on the AUTH-042 row noted that "never transmitted" is an implementation choice, not a prohibition; the statement and section now say so explicitly and a future notice channel is permitted as long as enforcement does not depend on it.
- Risk check: `bash scripts/check-spec-links.sh` exits 0 (193 IDs, 0 findings, index green); `cargo nextest run --workspace --test-threads 2` passes (753 tests, the known `stalled_sync_round_does_not_wedge_a_joined_space` hang excluded); the web unit suite is green (410 tests, i18n parity included) and `pnpm build:web` exits 0.
- Follow-up: none for this card. Inbound rate limiting is #504; the docs-sync admission gate named in AUTH-042 has no card yet.

## Trust cache seed serializes the current `TrustState`

### Scope

`packages/backend/tests/common/sqlite_seed.rs` — `batch_insert_trust_state_cache` now builds the `trust_state_cache.state_json` value from the domain types and serializes it, instead of writing a hand-made `serde_json::json!` literal. No production code, API or spec changes.

### Why lightweight

The fixture, not the behaviour, was stale. #307 put a bundle id beside the capabilities on every cached trust edge (`HashMap<String, TrustCaps>` became `HashMap<String, TrustGrant>`), so the flat `{"can_discover": …}` literal stopped decoding and `list_discoverable` answered `failed to decode trust cache for trust:granter-000:…`. That made the `memory-budget` step red on `main` at `bbe070b`, in `memory_budget_trust_discoverable_many_grants`.

### Risk check

Stronger than before, not weaker: the seeded value is now type-checked against the cached shape, so the next change to `TrustState` breaks this fixture at compile time instead of as a decode error inside a query. What the row contains is unchanged — 50 rows × 200 grants, both capabilities true, no bundle id.

### Follow-up

None. `TrustState` is built with `..TrustState::empty()`, so a new field it grows is picked up as its default; a new field on `TrustGrant` without a serde default fails to compile here, which is the point.

## 2026-11-18 — test(backend): verify atomic SQLite rollback on mid-batch event failure

- Scope: `packages/backend/tests/event_store_rollback_tests.rs`, `spdd/review/waivers/2026-11-18-event-batch-rollback-test.md`
- Why lightweight: adds integration test coverage for the existing SQLite transaction boundary in `SqliteTicketStore::append_events` and the post-commit projection refresh guard in `emit_strict` (Refs #168) without modifying any production code, schemas, or observable behavior.
- Risk check: tests run strictly against temporary `SqliteTicketStore` databases in `tempfile::tempdir()` using SQLite `BEFORE INSERT ON events` triggers to inject mid-batch failures; no shared state or runtime code paths are altered.
- Follow-up: none; production behavior and specifications remain unchanged.

## 2026-11-18 — fix(backend): prevent ExpiresAfter overflow and escape Cedar entity IDs

- Scope: `packages/backend/src/domain/ticket_policy/cedar.rs`, `packages/backend/src/services/invite_service.rs`, `packages/backend/src/store/projection_cache/mod.rs`
- Why lightweight: Targeted bugfix and security hardening for unchecked `ExpiresAfter` duration arithmetic and unescaped Cedar policy entity ID interpolation; preserves all public wire schemas and function signatures.
- Risk check: `TicketConstraint::ExpiresAfter { duration_secs: u64 }` JSON wire schema and `TicketPolicyEngine::generate_*` infallible `-> String` signatures are unchanged; `EntityId::escaped()` delegates directly to Cedar's own `str::escape_debug()` parser contract, and overflowing durations are rejected at invite creation with `400 Bad Request` while clamping/checking safely in policy generation and projection replay.
- Follow-up: None; `POST /api/tickets/constraints` (`handlers/tickets.rs`) can optionally call `invite_service::validate_constraints` in a separate PR if early `400` rejection on constraint updates is desired.

## 2026-11-18 — fix(backend): resolve hostnames and IPv6 in health-probe

- Scope: `packages/backend/src/bin/health-probe.rs` (replace `addr.parse::<SocketAddr>().expect(...)` with `ToSocketAddrs` resolution, IPv6 bracket handling, bounded 2s total connect budget, clean exit `1` on invalid inputs or connection failure, and unit tests), `spdd/review/waivers/2026-11-18-health-probe-ipv6-hostname.md`.
- Why lightweight: single-binary root-cause bugfix preventing a panic when `HEALTH_PROBE_HOST` is a hostname (for example `localhost` or a Compose service alias), an unbracketed IPv6 literal (for example `::1`), or an empty string, and rejecting invalid non-empty `BACKEND_STATS_PORT` values cleanly instead of falling back silently. No API, wire protocol, database schema, or `OPAUTH-001` TCP-only probing contract changes.
- Risk check: preserves `HEALTH_PROBE_HOST` (default `127.0.0.1`), `BACKEND_STATS_PORT` (default `46815`), the 2s total connect budget within Docker's 3s healthcheck timeout, `std`-only binary dependencies, and the `0`/`1` exit contract; verified with `cargo fmt`, `cargo clippy`, and `health-probe` unit tests.
- Follow-up: none.

## 2026-11-18 — fix(web): rotate home sweep cursor over tail shares

- Scope: `packages/web/src/client/home/homeSummaryStore.tsrx` (`nextSweepBatch`), `packages/web/src/client/home/homeSummaryStore.test.mts`.
- Why lightweight: Root-cause bugfix in the home summary sweep scheduler. `nextSweepBatch` reserved `HOME_ROW_COUNT` (3) slots for rendered rows and swept at most 3 non-home shares per tick, yet advanced `sweepCursor` by `MAX_FOLDERS_PER_TICK` (6) across the full share list, permanently starving tail shares when `gcd(6, N) > 3` (such as `N = 12` or `N = 18`) and skewing rotation for other counts. Rotating and advancing `sweepCursor` strictly over the non-home tail (`ids.slice(HOME_ROW_COUNT)`) restores round-robin coverage with no API, schema, dependency, or spec changes.
- Risk check: Full REASONS canvas is unnecessary; the change is confined to `nextSweepBatch` cursor arithmetic, preserves `HOME_ROW_COUNT` (3), `MAX_FOLDERS_PER_TICK` (6), and the `< 3 req/s` budget (`ATTN-005`), and restores complete folder sweep coverage (`ATTN-003`). Verified by unit tests across empty, `< 6`, multiples of 3 and 6 (`6, 9, 12, 18`), non-multiples (`7, 10, 13, 20`), and dynamic shrink/grow transitions.
- Follow-up: None.

## 2026-11-18 — fix(web): guard invalid expiry dates and maxUses in IssueTicketForm

- Scope: `packages/web/src/client/components/IssueTicketForm.tsrx` (`parseTicketExpiry` helper, single `now` snapshot in `buildConstraints`, pre-submit expiry date and limited-mode `maxUses` integer/range `[2, 10000]` validation, input error clearing across all form fields, and `role="alert"` on the error banner) and `packages/web/src/client/components/__tests__/IssueTicketForm.test.mts` (17 unit and component DOM tests).
- Why lightweight: targeted client-side input validation bugfix and missing unit test coverage (`RangeError` / `NaN` `durationSecs` on invalid expiry input, clamping of past deadlines to `1` second, and unguarded negative/fractional/out-of-range/non-finite `maxUses` values in `limited` reuse mode); no backend API, protocol, or living-spec contract changes.
- Risk check: `parseTicketExpiry` validates trimmed input against `Number.isFinite(ms)`, 4-digit RFC 3339 year bounds (`0..9999`), and `ms > now`, and `handleIssueTicket` validates `Number.isInteger(maxUses) && maxUses >= 2 && maxUses <= 10000` in `limited` mode before `isBusy` transitions, sharing a single `Date.now()` snapshot with `buildConstraints`. Verified with `pnpm lint`, `pnpm format:check`, `pnpm --filter @kinhive/web exec tsrx-tsc -p tsconfig.json --noEmit`, `pnpm build:web`, and `pnpm test:frontend:unit` (17 tests in `IssueTicketForm.test.mts`).
- Follow-up: none (if localized keys for invalid/past expiration or `maxUses` range errors are added to `packages/web/src/client/i18n/{en,pl}.mts` later, inline validation messages can switch to `t(...)`).

## Propagate SQLite persistence errors in join_service

### Scope

`packages/backend/src/services/join_service.rs` (`setup_root_path` and `finalize_join`), unit tests in `packages/backend/src/services/join_service.rs`, and this waiver.

### Why lightweight

Clear-root-cause bugfix: `setup_root_path` logged and swallowed `upsert_read_mirror_root` failures before starting background read-sync, and `finalize_join` discarded `insert_joined` errors via `.ok()` before recording `ShareJoined` activity. No API schema, wire format, or living-spec invariant changes.

### Risk check

Both persistence calls now log via `tracing::error!` and return `AppError::internal(...)` before subsequent side effects (`start_read_sync_background` and `record_activity`), matching the existing `upsert_space_author` and `emit_one_strict` error propagation in the same file. Verified with `cargo fmt --all --check`, `cargo clippy --workspace --tests -- -D warnings`, `cargo nextest run --workspace --lib`, and relevant backend integration test targets.

### Follow-up

None.

## 2026-11-18 — fix(perf): batch blob authorization and mirror state transactions

- Scope: `packages/backend/src/blob_auth.rs`, `packages/backend/src/services/share_service/mirror_sync.rs`, `packages/backend/src/store/mirror_state/mod.rs`, `packages/backend/tests/blob_auth_security.rs`, `spdd/review/waivers/2026-11-18-perf-blob-auth-mirror-sync.md`
- Why lightweight: Targeted SQLite and authorization performance/contention fixes (single peer-grant projection per `get_many` batch while preserving full-batch hash examination under `AUTH-021`, transactional batching of mirror-state updates and local-extra discovery, and 5s SQLite `busy_timeout`) with no observable API or behavioral contract changes.
- Risk check: Existing authorization invariants (`AUTH-021`, fail-closed store errors, immediate revocation reflection) and mirror sync atomicity/conflict behavior are preserved and verified by unit tests plus integration suites.
- Follow-up: None required.

## 2026-11-18 — docs(specs): regenerate the invariant index for the new web-server tests

- Scope: `specs/invariants.md`
- Why lightweight: `specs/invariants.md` is generated by `scripts/check-invariants.mjs`, and it lists the tests bound to every invariant. The tests added in this branch cite `WEBPROXY-002`, `WEBPROXY-003`, `WEBPROXY-004` and `WEBPATH-001`, so the committed index no longer matched a regeneration and `pnpm check:spec-links` failed on the PR head. This commit is the generator's own output; no normative statement changes.
- Risk check: `bash scripts/check-spec-links.sh` passes on the resulting tree, and the four changed rows differ only in their bound-test lists — no rule text, anchor or ID changes.
- Follow-up: none.

## 2026-11-18 — refactor(store): standardize best-effort event emission naming

- Scope: `packages/backend/src/store/event_emitter.rs`, `packages/backend/src/services/share_service/sync_registration.rs`, `packages/backend/src/services/share_service/mirror_sync.rs`, 10 integration test files in `packages/backend/tests/` (`api_authorization.rs`, `api_entitlements.rs`, `api_grants.rs`, `api_tickets.rs`, `claim_security.rs`, `entitlement_tests.rs`, `invite_retention.rs`, `join_pipeline_tests.rs`, `projection_cache_tests.rs`, `ticket_store_tests.rs`), `packages/backend/README.md`, `spdd/review/waivers/2026-11-18-standardize-emit-best-effort.md`.
- Why lightweight: mechanical rename (`emit`/`emit_one` -> `emit_best_effort`/`emit_one_best_effort`), rustdoc clarification of the silent-failure vs strict contract, and migration of test-seeding fixtures to `emit_strict` completing #167. No domain logic, HTTP API, persistence schema, or observable sync behavior changes; all three `SyncEvent` sites retain best-effort semantics.
- Risk check: behavior-neutral rename and test fixture tightening; verified via `cargo fmt --all --check`, `cargo clippy --workspace --tests -- -D warnings`, `cargo nextest run --workspace --lib`, targeted backend integration suites, `prettier --check`, and `pnpm check:openapi:generated`.
- Follow-up: maintainer review on whether `SyncEvent::ReadSyncStarted` (`sync_registration.rs`) and `SyncEvent::WatcherStarted` (`sync_registration.rs`) should remain `emit_one_best_effort` or move to `emit_one_strict` (#167).

## 2026-11-18 — fix(trust): reject delimiter, whitespace, and control chars in trust IDs

- Scope: `packages/backend/src/services/trust_service.rs` (reject `:`, whitespace, and control characters in `validate_grantee` and `validate_space_id` while preserving synthetic non-hex IDs and the `"*"` wildcard error contract; add `validate_bundle_id` rejecting whitespace/control chars while still allowing `:` for `"new-space:<space_id>"` bundles; validate `space_id` in `grant_new_space_defaults`; skip malformed cache keys in `list_discoverable`; add unit tests).
- Why lightweight: Targeted input-validation bugfix preventing composite trust stream key delimiter collisions (`trust:{granter}:{grantee}`) and malformed identifiers. No new domain entities, persistence schema changes, or cross-module architectural changes are introduced, and existing API contracts (including synthetic non-hex IDs and `"new-space:<space_id>"` bundle IDs) remain unchanged.
- Risk check: `cargo fmt --all --check` (0), `cargo clippy --workspace --tests -- -D warnings` (0), `cargo nextest run --workspace --lib` (303/303 passed, including 9 new `trust_service::tests`), `cargo nextest run --test api_trust` (16/16 passed), `cargo nextest run --test api_grants` (23/23 passed), `pnpm format:check` (0), and `bash scripts/hooks/secret-guard.sh --staged` (0).
- Follow-up: None.

## 2026-11-18 — fix(watcher): abort debounce task when ingest task exits

- Scope: `packages/backend/src/fs/watcher.rs` (private `AbortOnDrop(tokio::task::AbortHandle)` guard moved into `ingest_handle`, `start_watcher_with_config` helper extracted for deterministic test configuration, plus `notify_debounce_handle_is_aborted_when_open_doc_fails` and `notify_debounce_handle_is_aborted_when_resolve_author_fails_and_allows_restart` unit tests), this entry.
- Why lightweight: targeted root-cause bugfix preventing `debounce_handle` task leaks when `ingest_handle` exits early (e.g. `open_doc` or `resolve_author` failure) or unwinds. No API, protocol, persistence, or observable watcher behavior changes; the fix restores `WatcherManager::prune_finished`'s existing cleanup contract so dead watchers do not linger or block restarts.
- Risk check: the change is isolated to `WatcherManager::start_watcher_with_config` in `packages/backend/src/fs/watcher.rs` and preserves `vec![debounce_handle, ingest_handle]` in `self.watchers`. Dropping `AbortOnDrop` on any exit of `ingest_handle` calls `AbortHandle::abort()` (idempotent if `stop_watcher`/`stop_all` already aborted it), dropping the `notify` watcher and closing the channel promptly without altering debouncing or polling behavior. Verified: `cargo fmt --all --check` clean; `cargo clippy --workspace --tests -- -D warnings` clean; `cargo test -p kinhive-backend --lib fs::watcher::tests` 6/6 pass; `cargo nextest run --workspace --lib` 307/307 pass; `cargo nextest run -p kinhive-backend --test notify_latency --test polling_alias_scan --test read_only_source --test space_removal_restart --test api_share_purge --test api_share_removal --test api_share_removal_reclaims --test mirror_free` 39/39 pass.
- Follow-up: None.

## 2026-11-18 — fix(web): handle 404 sync progress, 401 diagnostics auth, and deferred blob revocation

- Scope: `packages/web/src/client/api-rest.mts`, `packages/web/src/client/api-rest.test.mts`, `packages/web/src/client/utils/diagnosticsExport.mts`, `packages/web/src/client/utils/diagnosticsExport.test.mts`
- Why lightweight: targeted root-cause bugfixes in the web REST client and diagnostics download helper (`getShareSyncProgress` returning `null` on HTTP `404` instead of throwing, `fetchDiagnosticsBundle` invoking `handleUnauthorized` on HTTP `401`, and `saveBlob` deferring `URL.revokeObjectURL`), paired with unit tests
- Risk check: `requestNullable` is scoped exclusively to `getShareSyncProgress` so non-nullable endpoints continue rejecting `404` and `WEBCLIENT-001` validation continues rejecting HTTP `200` `null`; `handleUnauthorized` reuses the existing `adminToken.mts` auth gate without reload loops; `saveBlob` defers URL revocation by `OBJECT_URL_REVOKE_DELAY_MS` (`60_000` ms)
- Follow-up: none

# 2026-11-18 — fix(web): web-server-error-and-abort-handling

- Scope: packages/web/src/server.test.mts
- Why lightweight: Root-cause bugfix for timing race in web server test.
- Risk check: Test-only change to address a timing race; no production code behavior change.
- Follow-up: None required.

## 2026-11-18 — fix(web): harden static file errors, proxy aborts, headers, and MIME types

- Scope: `packages/web/src/server.mts`, `packages/web/src/server.test.mts`
- Why lightweight: targeted root-cause error-handling, abort-lifecycle, header-forwarding, and MIME-map fixes within the existing `packages/web/src/server.mts` HTTP server and `/api` proxy (guarded `fs.statSync`/`fs.readFileSync` with `realpathSync` containment for `index.html`, `createReadStream` error/close handling, `req.on("close")` settlement for aborted request bodies, upstream proxying over `node:http`/`node:https` with explicit socket destruction on downstream `res.on("close")` or timeout, `node:zlib` response decompression with compressed `content-encoding`/`content-length` header stripping, `expect` and hop-by-hop header filtering without auto-following redirects, multi-value `set-cookie` forwarding, and expanded static MIME types).
- Risk check: confined to `packages/web/src/server.mts` and its integration test suite with no new modules, API endpoints, or spec changes; preserves `WEBHOST-001`, `WEBPROXY-001` through `WEBPROXY-004`, `WEBPATH-001` (`404` on unknown routes/directories), and `DELEGAUTH-001` verbatim request header forwarding.
- Follow-up: none — verified with integration and unit tests in `packages/web/src/server.test.mts`.

# Lightweight Waiver Entry

## 2026-11-19 — docs(structure): repair stale repo tree and theme claims in docs/05

- Scope: `docs/05-project-structure-and-guidelines.md` only. No code or spec contract changes.
- Why lightweight: doc correction. The repository-structure block still showed `test_search_ui.spec.ts` at the repo root (the spec lives under `tests/e2e/` since the Playwright suite moved there) and `reconciler.rs` as a file (now the `reconciler/` module directory). The Theme System section described a `localStorage` key `theme-mode` (the code uses `theme`), a `utils/theme.mts` utility that does not exist (the logic lives in `components/ThemeToggle.tsrx`), a light-only default (the code falls back to `prefers-color-scheme`), and `bg-[var(--color-…)]` syntax (components use the Tailwind v4 `bg-(--color-…)` form). Each line was re-pointed at the current code.
- Risk check: prose-only edit in a guidance document; every corrected claim was verified against the current tree and source before writing (`ls` of `packages/backend/src/reconciler/`, `tests/e2e/`, `packages/web/src/client/components/ThemeToggle.tsrx`, `utils/__tests__/theme.test.mts`). `pnpm lint` / `pnpm format:check` unaffected.
- Follow-up: none.

## 2026-11-19 — fix(backend): saturate extreme env-derived config arithmetic

- Scope: `packages/backend/src/config.rs` (apply-batch MiB→byte multiply), `packages/backend/src/services/compaction.rs` (idle/interval/event-threshold comparisons, extracted pure `compaction_due`), `packages/backend/src/services/invite_retention.rs` (retention cutoff), plus their unit tests.
- Why lightweight: bugfix — saturating conversions replace three spots where an operator-set env value panics (`multiply with overflow`, `TimeDelta::days out of bounds`) or wraps a `u64` threshold negative, which would compact on every idle tick. No spec, API, or behavior change inside documented ranges.
- Risk check: `cargo fmt --all --check`, `cargo clippy --workspace --tests -- -D warnings`, `pnpm lint`, `pnpm format:check` clean; `pnpm test:backend:fast` 337/337 pass. New tests panic on main and pass on the branch.
- Follow-up: `start_compaction_loop`'s tick period (`compaction_idle_threshold_secs`) is left as-is — a huge value just means the loop effectively never wakes, matching what the operator asked for.
- Review: per PR feedback, `from_env` emits one `tracing::warn` per env override beyond its representable range (`warn_unrepresentable`), so a saturated clamp is visible at startup instead of silent. `INVITE_LINK_RETENTION_DAYS` warns when `now - retention_days` underflows chrono's range (the real clamp point), not only when `days` overflows; the new tests carry `Spec:` bindings to the `from_env` convention (IROH-002).

## 2026-11-19 — docs(spdd): re-pad the invariant-layers analysis tables

- Scope: `spdd/analysis/GGQPA-XXX-20261118-[Analysis]-invariant-layers-and-idea-base.md`
- Why lightweight: formatting fix with a mechanical root cause — the file's markdown tables were authored with padding borrowed from a wider neighbour cell, so `pnpm format:check` (prettier) rewrote every table on `main` since #527 merged
- Risk check: the diff is table padding plus the delimiter dash runs; `git diff -w` leaves only those five delimiter lines, and no cell text, prose, or diagram body changes, so the rendered document is identical
- Follow-up: none

## 2026-11-19 — fix(web): clamp formatBytes unit index and cover PiB

- Scope: `packages/web/src/client/utils/formatters.mts`, `packages/web/src/client/utils/formatters.test.mts`, `specs/web-infrastructure.md`, `spdd/review/waivers/2026-11-19-formatbytes-unit-table-bounds.md`.
- Why lightweight: root-cause bugfix in a pure display helper. `Math.floor(Math.log(bytes)/Math.log(1024))` produced an out-of-range index for inputs >= 1 PiB, fractional byte counts and non-positive/NaN input, rendering "1.00 undefined"/"NaN undefined" in `SelectionTreePanel` sizes; `Infinity` additionally clamped to `PiB` and rendered "Infinity PiB". The fix guards non-finite and non-positive input, adds `PiB` to the unit table and clamps the index. No API, schema or behavior contract changes.
- Risk check: behavior change is confined to previously-broken renders; verified via `pnpm lint`, `pnpm format:check`, `cargo fmt --all --check`, `cargo clippy --workspace --tests -- -D warnings`, and `pnpm test:frontend:unit` (7 formatter tests pass, including new regression cases).
- Follow-up: none.

# Lightweight Waiver Entry

## 2026-11-19 — docs(idea): write-area invariants and the grant-lapse correction

- Scope: `idea/write.md` (new), `idea/README.md`, `spdd/analysis/GGQPA-XXX-20261118-[Analysis]-invariant-layers-and-idea-base.md`, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`. No code, no `specs/` contract changes, no new normative IDs.
- Why lightweight: docs only. Delivers roadmap step (b) of the idea layer — the write-area idea file, drafted for owner review — and pays the debt the same analysis recorded against it: R8 § 6.5.14 / P-CAP-15 still described a lapsed grant as deleting what the holder mirrored, while owner review #527 decided a lapse ends the permission but leaves the synced copy, freeing that storage being the holder's own decision. Every passage repeating the old consequence is aligned the same way; the § 10.16 and § 11.2 records keep their verbatim text with the correction marked beside them.
- Risk check: prose-only edits. The idea file carries no citations, and every statement either traces to an O-id in the #527 analysis § 2.1 or is marked `derived — needs owner confirmation` inline; nothing derived is promoted. `pnpm check:spec-links` unaffected — no `specs/` change and no new `§` reference: `idea/` is outside the gate's scanned roots and `spdd/` findings are advisory-only. `prettier` verified by inspection (the README table was re-padded to the new column width).
- Follow-up: owner review promotes or adjusts the derived statements (the § 6 Q2 answer of the #527 analysis).

## 2026-11-19 — chore(deps): upgrade the iroh family to 1.5.0 (#547)

- Scope: `packages/backend/Cargo.toml` (runtime requirement at line 17 and the `test-utils` dev-dependency at line 58), `packages/protocol/Cargo.toml` (line 10), `Cargo.lock`.
- Why lightweight: dependency bump with no new business logic — `iroh` 1.5.0 is semver-compatible with every API the workspace calls (`presets::N0`, the endpoint builder and hooks, `RemoteInfo`/`TransportAddrUsage`, `DocTicket`, `FsStore`, `BlobsProtocol`), so the deliverable is the manifest bump, the regenerated lock and proof that nothing else moved. It carries the 1.4.2 security fixes (relay close/DoS handling, WebSocket ping floods, invalid relay URL silencing the endpoint, relay disconnecting a third-party client) and keeps the workspace on the branch n0 still patches.
- Risk check: `Cargo.lock` moves only the iroh family and its transport dependencies — `iroh`, `iroh-base`, `iroh-dns`, `iroh-relay` to 1.5.0, `noq`/`noq-proto`/`noq-udp` to 1.5.0, `netwatch`/`portmapper` 0.19.3 → 0.20.2 (required by `iroh 1.5.0`; neither type appears in iroh's public API), plus their transitive updates (`igd-next`, `netdev`, `netlink-proto`, `tokio-rustls-acme` under `iroh-relay`). The satellites stay pinned by `iroh-docs 0.101.0`: `iroh-blobs` 0.103.1, `iroh-docs` 0.101.0, `iroh-gossip` 0.101.0. No `.rs` file changes, so no ALPN, ticket, wire or data-layout change; the OpenAPI document is byte-identical.
- Follow-up: adopting stream affinity (`SendStream::set_affinity`, `paths.wait_closed`/`wait_any`) is a separate design change and stays out of scope, as does the self-hosted relay (Story 96).

## 2026-11-19 — docs(backend): state the enforced watcher-config bounds

- Scope: `packages/backend/src/fs/watcher_config.rs` (field and struct doc comments only).
- Why lightweight: doc-only correction — no code, spec or test change. The field docs advertised "range X–Y" per env var, but `from_env()` enforces only safety floors plus the parallelism and scan-timeout caps, and `tests/e2e_sync.rs`/`polling_alias_scan.rs` deliberately override below the documented minima (`WATCHER_POLL_MIN_SECS=1`; `WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR=64`, which clamps to the 4 KiB floor), so the bands were restated as recommended ranges.
- Risk check: comment text only; `cargo fmt`/`clippy` re-verified and the pinned unit tests still describe the code. The `linux_nice_level` comment states only what the `setpriority` call site does: the kernel clamps to −20..19 and a negative value fails without `CAP_SYS_NICE` (logged warning). `specs/watcher-behavior.md` WATCH-005's "clamp to the nearest documented bound" wording predates the floor-only enforcement and is left for a spec-side change.
- Follow-up: amend WATCH-005 to match floor enforcement, or implement band clamping (would require updating e2e overrides) — a decision beyond this docs fix.

## 2026-11-22 — feat(deploy): hot-patch a stack that is not the read-only production pair

- Scope: `scripts/hot-patch-remote.sh`, `scripts/hot-patch.sh`, `scripts/tests/hot-patch-remote.test.sh`, `docs/10-deployment.md`
- Why lightweight: deploy tooling only — no application code, no spec, no infra. Story #566 spells out the three host-side knobs (`KINHIVE_COMPOSE_FILE`, `KINHIVE_DOCKER`, `KINHIVE_ALLOW_TAG_BASE`) and their edge cases; the new test file pins all five verification cases plus the unchanged digest path against an argv-recording docker stub.
- Risk check: the defaults are unchanged — same compose file name, a bare `docker`, the digest-only base and the same refusal. The tag path exists only under an explicit `KINHIVE_ALLOW_TAG_BASE=1`, refuses `:latest` and requires the image to be present on the host; the hot-patch stays the last writer of `.env` and `deploy-state.json` is untouched.
- Follow-up: none.

## 2026-11-23 — fix(sync): a Create never overwrites a local file raced into the cycle

- Scope: `packages/backend/src/sync/apply.rs`, `packages/backend/src/sync/apply/write.rs`, `packages/backend/src/sync/apply/outcome.rs`, `packages/backend/src/sync/safe_root.rs`, `packages/backend/src/services/share_service/mirror_sync.rs`, `packages/backend/src/sync/apply/tests.rs`, `specs/invariants.md` (regenerated index), this waiver entry.
- Why lightweight: root-cause bugfix for GH #570. `write_mapped` fell back to `WriteMode::Replace` when a `CreateNew` hit `AlreadyExists` with no differently-named fold sibling, overwriting a byte-identical local file created inside the discovery→apply window. A file occupant now returns a `LocalPathBlocked` failure that `collect_sync_batch_ops` records as `IncomingSharedPathBlocked` (SPACE-001/003); a directory occupant keeps the prior write-failure path.
- Risk check: the change is confined to the `AlreadyExists` branch of a `CreateNew` write; the case-fold aliasing arm (`Some(blocking)`) is untouched, and `Update`/`Rename` never pass `WriteMode::CreateNew`. Regression coverage: `sync::apply::tests::raced_local_file_blocks_incoming_create` (fails on the old code), `collect_sync_batch_ops_maps_results_and_conflicts_in_order` extended for the new result→conflict mapping; the issue's option Q1 (raise the conflict, never adopt/replace) is the implemented semantic.
- Follow-up: none.

## 2026-11-23 — fix(backend): purge skips mirrored paths that resolve through symlinks

- Scope: `packages/backend/src/services/share_service/lifecycle.rs`, `packages/backend/src/services/share_service/lifecycle/tests.rs`, `packages/backend/src/sync/safe_root.rs`, `specs/invariants.md`, `spdd/review/waivers/2026-11-23-fix-purge-symlink-escape.md`.
- Why lightweight: root-cause security bugfix for GitHub issue #558. `remove_materialized_files` deleted mirrored entries with plain `root.join(rel)` path operations, so a directory symlink planted inside the mirror root redirected deletes outside it. The fix routes purge deletes through the existing `SafeRoot` handle-bound containment (DOC-KEY-006): a mirrored path whose parent chain or target is a symlink is refused, logged and skipped. `SafeRoot` gains `remove_dir` (`unlinkat` with `AT_REMOVEDIR`) so the emptied-directory prune is bound to directory handles too. No API, schema or behavior contract changes.
- Risk check: behavior change is confined to deletes that previously escaped the mirror root; verified via `cargo test --lib` with new regression tests covering the symlinked-parent and symlinked-target cases plus the unchanged SPACE-005 flow (files deleted, emptied dirs pruned, empty root removed, local-only files kept).
- Follow-up: none.

## 2026-11-24 — docs(agents): require jitter on every retry and backoff delay

- Scope: `.github/copilot-instructions.md`, `.github/instructions/backend.instructions.md`
- Why lightweight: docs-only guideline text; no production code or behaviour change
- Risk check: no executable surface; the rule matches the shipped reference implementation in `packages/web/src/client/utils/polling.mts` and the hardening card #581
- Follow-up: #581 applies the rule to the four backend delays and updates `specs/` where the bounded backoffs are described

## 2026-11-26 — test(deploy): bind the web healthcheck probe to the base-agnostic path

- Scope: `packages/web/src/deployment-topology.test.mts`, `specs/deployment-security.md` (CONTAINER-002), this entry.
- Why lightweight: a bound test and the spec sentence it cites kept naming the distroless `/nodejs/bin/node` after `822bf516` (#557, PR #588) changed both production probes to `${KINHIVE_WEB_PROBE:-/proc/1/exe}`; `pnpm --filter @kinhive/web test:unit` was red on `main` and took the whole `pnpm test:ci` gate with it. Test-only correction plus the spec text — no production code, API, schema or wire change.
- Risk check: the assertion is exact rather than relaxed, so a fixed base path turns it red (verified by injecting `/nodejs/bin/node` and `/usr/local/bin/node` into the compose probe and reading the failure), while the `/api/nodeInfo` body check and the "no bare `node` argument" check stay. The invariant index copies CONTAINER-002's first sentence, which is unchanged, so `specs/invariants.md` needs no regeneration.
- Follow-up: none.

## 2026-11-27 — docs(deploy): probe web health with the base-agnostic path

- Scope: `docs/10-deployment.md`, `docs/11-synology-deployment.md`, `docs/12-joiner-quickstart.md`, `docs/12-joiner-quickstart.pl.md`, this entry.
- Why lightweight: the NAS and joiner compose examples and one deployment sentence still named the distroless `/nodejs/bin/node` after `822bf516` (#557, PR #588) changed both production probes to `${KINHIVE_WEB_PROBE:-/proc/1/exe}`; a reader copying an example onto the published `node:26-slim` image gets a web container that reports `unhealthy`. Documentation only — no code, API, schema or wire change.
- Risk check: `docker compose config` on each extracted example resolves the web healthcheck to `CMD /proc/1/exe -e fetch(…/api/nodeInfo)`, so a copied file is healthy on either base; `git grep -n '/nodejs/bin/node' -- docs/` now names only the Dockerfile-entrypoint explanation, where the distroless path is still true; `pnpm check:spec-links` and `prettier --check` are clean.
- Follow-up: none.
