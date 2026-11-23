# Lightweight Waiver Archive: 2026-10

Archived: 2026-11-23

---

## 2026-10-21 — Tier-1 dependency update (`cargo update` + `pnpm update`)

- Scope: Cargo.lock, package.json, pnpm-lock.yaml
- Why lightweight: Tier-1 dependency update, all bumps stay within declared semver ranges (no majors, no pre-releases). No source changes; only lockfiles and caret ranges in package.json move.
- Risk check: Full backend verification green — `cargo fmt --check` clean, `cargo clippy --tests -- -D warnings` clean, `cargo nextest` 332 passed / 7 skipped / 0 failed. Frontend `pnpm lint` clean and `pnpm --filter @kinhive/web test:unit` 123 passed / 0 failed. No behavior change — lockfile-only.
- Follow-up: Prettier bumped 3.8.3 → 3.9.10 which reformats union types (e.g. `types.mts`), so `pnpm format:check` now flags 20 pre-existing `.tsrx`/`.mts` files (not touched by this commit). Run a separate `pnpm format` pass (or pin prettier) in a follow-up commit.

## 2026-10-22 — AGENTS.md + Story 19 dependabot triage update

- Scope: AGENTS.md (new), requirements/[User-story-19]dependabot-security-alert-triage.md
- Why lightweight: docs/requirements-only; no source or behavior change.
- Risk check: AGENTS.md is the project-context file for agents (stack, toolchain, SPDD rules, git conventions); Story 19 adds a risk-acceptance note for the `braces` alert (no patched version upstream). No code touched.
- Follow-up: bump `braces` when upstream publishes a patched version (tracked in Story 19).

## 2026-10-22 — Dependency security update (Dependabot alert remediation)

- Scope: package.json, packages/web/package.json, pnpm-lock.yaml
- Why lightweight: Dependency update to remediate open GitHub Dependabot alerts (npm, all dev/build-time). Bumps storybook 10.4.1 → 10.6.3, vite 8.0.14 → 8.3.5, postcss 8.5.15 → 8.5.31 (all within declared ^major range), plus pnpm `overrides` pinning patched versions of transitive vulnerable deps (devalue ≥5.9.3, browserslist ≥4.28.7, ws ≥8.21.0, source-map-js ≥1.2.2, baseline-browser-mapping ≥2.11.0). One deliberate deviation: vitest bumped 4.1.12 → 5.0.5 (major), a dev-only test runner, verified green below.
- Risk check: `pnpm audit` dropped from 38 findings (1 critical, 16 high, 17 moderate, 4 low) to 1 high. Frontend `pnpm lint` clean, `pnpm build:web` green (vite 8.3.5, 126 modules), `pnpm --filter @kinhive/web test:unit` 123/123 passed on vitest 5.0.5. No source files touched — lockfile + version ranges only.
- Follow-up: 1 remaining high = braces (transitive via bash-language-server → fast-glob → micromatch → braces), advisory GHSA-vfj7-8cjw-p6xm has no patched release yet (latest is 3.0.3). Re-check when a fix lands. The pre-existing prettier 3.9.10 `format:check` divergence on 20 files from the 2026-10-21 tier-1 bump is unrelated and still open.

## 2026-10-22 — Event compaction retention boundary (off-by-one-ms)

- Scope: packages/backend/src/store/event_store.rs
- Why lightweight: Bugfix with a clear root cause. `compact_terminal_streams` filtered with `created_at < cutoff`; when `retention_days=0` the cutoff is `now` at millisecond precision, so events appended in the same millisecond were never eligible and the first compaction deleted 0 instead of the expected 3 (`compaction_is_idempotent` failed deterministically in CI). One-character fix (`<` → `<=`).
- Risk check: The inclusive boundary only widens deletion to events exactly at the cutoff — for any positive retention the difference is sub-millisecond and irrelevant (`retention_window_preserves_recent_events` still deletes 0 at 1000 days). All 3 `event_compaction` integration tests pass locally.
- Follow-up: None.

## 2026-10-22 — Fix CI spec-link gate (api_node_info.rs, api_sync.rs)

- Scope: packages/backend/tests/api_node_info.rs, packages/backend/tests/api_sync.rs
- Why lightweight: Adds the missing `/// Spec:` doc links to two backend test files so the `check-spec-links` CI step passes. Docs-only — no runtime or test-logic changes.
- Risk check: Only doc comments added directly above existing `#[tokio::test]` attributes; test bodies untouched. `bash scripts/check-spec-links.sh` now exits 0 (all 26 backend test files linked).
- Follow-up: None.

## 2026-10-22 — Prettier 3.9.10 reformat (union types + markdown tables)

- Scope: packages/web/src/client/** (18 .tsrx/.mts files), docs/spdd-migration.md, docs/spdd-workflow-reference.md
- Why lightweight: formatting-only change from the prettier 3.8.3 → 3.9.10 bump in the tier-1 dependency update. No behavior or logic change.
- Risk check: `pnpm format:check` clean after change; diff is purely line-wrap (union-type collapses, markdown table column reflow). No semantic changes.
- Follow-up: None.

## 2026-10-22 — ShareSyncStatus test: whitespace-insensitive waiting-state assertion

- Scope: packages/web/src/client/components/**tests**/ShareSyncStatus.test.mts
- Why lightweight: Bugfix with clear root cause. The prettier 3.9.10 reformat (PR #13) wrapped the "Sync status will appear here after this folder starts exchanging changes." string literal in `ShareSyncStatus.tsrx` across two lines, inserting a newline into the rendered `textContent`. The test asserted the exact substring "starts exchanging changes", which no longer matched the whitespace-joined text. Test-only — normalize whitespace before asserting.
- Risk check: Test-only change; the component's browser output is unaffected (HTML collapses the whitespace). Full frontend unit suite 123/123 passes locally.
- Follow-up: None.

## 2026-10-22 — Story 22: drop minimatch pnpm override + bump bash-language-server

- Scope: package.json, pnpm-lock.yaml, requirements/[User-story-22]drop-minimatch-override.md, requirements/README.md
- Why lightweight: Dependency update within semver (bash-language-server 5.6.0 → 5.8.1, minor) plus removing a now-unnecessary pnpm override. No runtime code changes.
- Risk check: bash-language-server 5.8.1 depends on editorconfig 3.0.2 → minimatch ~10.2.4 (≥10.2.3), so the vulnerable editorconfig@2.0.1 → minimatch@10.0.1 chain (the override's original reason) is gone. `pnpm audit` reports no minimatch finding (remaining 1 high = braces, unrelated). `pnpm lint` green. One deliberate deviation from the story's literal "no minimatch<10.2.3" acceptance: minimatch@5.1.9 remains via @redocly/openapi-core@1.34.21's exact pin — verified 0 audit findings (different major line, not in the ReDoS advisory's vulnerable range), so harmless. The override was blanket (`minimatch@<10.2.3`) and had been silently forcing @redocly from its pinned 5.1.9 up to 10.2.6; removing it restores @redocly's intended pin.
- Follow-up: None for this story. Story 19's remaining braces alert (bash-language-server → fast-glob → micromatch → braces) is tracked separately.

## 2026-10-22 — Story 23 artifact reconciliation (review decisions)

- Scope: spdd/analysis/GGQPA-023-202610221321-[Analysis]-event-stream-compaction.md, requirements/[User-story-23]event-stream-compaction-and-cleanup.md, packages/backend/README.md
- Why lightweight: Docs-only — marks the analysis's Open Questions as resolved (answers given in the review thread) and reconciles the story's "Activity Log Preservation" references with the drop decision, plus checks off the Phase 1/2/4 acceptance criteria that shipped and documents the compaction env vars in the backend README.
- Risk check: No code changes. The story's activity-log references (Design, What Must Be Preserved, acceptance criteria, DELETE query, risk table, dependencies) are updated to reflect the in-memory activity log (no `event_id`). Phase 3 marked deferred.
- Follow-up: None. Phase 3 (non-terminal snapshot-fold) remains deferred.

## 2026-10-22 — Story 60: Playwright Agent CLI migration (MCP → CLI)

- Scope: package.json, pnpm-lock.yaml, .vscode/mcp.json, opencode.jsonc, .devcontainer/{README.md,devcontainer.json,post-create.sh}, scripts/playwright-mcp-devcontainer.sh (deleted), .gitignore, .dockerignore, requirements/[User-story-60]playwright-agent-cli-migration.md, requirements/README.md
- Why lightweight: Tooling-only change — replaces the `@playwright/mcp` MCP server with the `@playwright/cli` Agent CLI (devDependency swap + config/allowlist edits). No runtime behaviour of kinhive changes; `@playwright/test` (E2E) is untouched.
- Risk check: `@playwright/cli@0.1.22` resolves (`playwright-cli --version` → 0.1.22); no `@playwright/mcp` remains in package.json or pnpm-lock.yaml; no playwright MCP entry left in `.vscode/mcp.json` or `opencode.jsonc`; `.playwright-cli/` (the CLI's snapshot/session dir) is now gitignored/dockerignored. Browser smoke test (`open`/`snapshot`/`screenshot`) and `pnpm test:e2e:quick` are left to the devcontainer/CI — no browser is installed in this agent container, and `@playwright/test` (`^1.64.1`) plus all test files are unchanged, so E2E is unaffected. The existing `bash: {"*": "allow"}` opencode permission already covers `playwright-cli` shell invocation, so no separate allowlist entry was needed. devcontainer.json edited by exact string replacement (JSONC — the patch tool's strict-JSON validator rejects it), then re-parsed clean.
- Follow-up: None. (Optional `playwright-cli install --skills` for Claude Code/Copilot skill integration is out of scope per the story.)

## 2026-10-22 — Story 61 draft (clean up pnpm overrides when upstream ships patches)

- Scope: requirements/[User-story-61]clean-up-pnpm-overrides-when-upstream-ship-patched-versions.md, requirements/README.md
- Why lightweight: Requirements-only — a new deferred user story documenting the follow-up to remove the temporary pnpm overrides introduced in commit 81818e8, plus the regenerated requirements dashboard. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation. Dashboard regenerated cleanly (60 stories).
- Follow-up: Execute the story (remove overrides) once upstream direct dependencies ship patched ranges.

## 2026-10-23 — chore: union-merge for additive SPDD files

- Scope: .gitattributes
- Why lightweight: Tooling tweak — marks `spdd/review/lightweight-waiver.md` and `requirements/README.md` as `merge=union` so parallel PRs stop conflicting on the two files whose documented resolution rule is already "keep both entries". No code changes.
- Risk check: Git-level merge strategy only; union semantics match the existing manual resolution, and the dashboard is regenerated by the pre-commit hook on any `requirements/` change.
- Follow-up: none.

## 2026-10-23 — feat: hot-patch loop + runtime bump to cc-debian13

- Scope: packages/backend/Dockerfile, scripts/hot-patch.sh, docs/10-deployment.md
- Why lightweight: Tooling + deploy-iteration change. The new script is a development-only loop (build a static musl binary, docker cp into the running container, restart, verify; CI images stay the source of truth) and the runtime base bump (distroless cc-debian12 to cc-debian13) keeps the container current. No application code changes.
- Risk check: The backend binary links only libc + libgcc (verified with ldd) — both present in cc-debian13. The script is additive and never runs in CI or production deploys; the Ansible playbook path is untouched.
- Follow-up: none.

## 2026-10-23 — fix: entitlement claim must resolve the ticket via the entitlement, not a byte-exact ticket string

- Scope: packages/backend/src/protocol/entitlement_claim.rs, packages/backend/src/handlers/join_pipeline.rs, packages/backend/src/services/invite_service.rs, packages/backend/tests/join_pipeline_tests.rs
- Why lightweight: Bugfix with a clear root cause — the joiner rebuilds the DocTicket string from the invite (`DocTicket::new(capability, nodes)` from `space_id` + `source_nodes`), which does not match the issuer's stored `doc.share()` serialization byte-for-byte, so `find_projected_issued_ticket_by_string` missed an actually-issued ticket and the claim was denied with "ticket not issued by this node". The claim now resolves the issuing ticket via `projected_entitlement_by_id` → `get_projected_issued_ticket` (the entitlement already had to belong to the ticket), with the raw-string match kept only as a cross-ticket consistency check; `validate_local_ticket` gets the same entitlement fallback for local/self redeems.
- Risk check: No new trust surface — the invite already carries the entitlement id (the actual capability), and the ownership check `ent.issued_ticket_id == issued.id` is preserved by construction. Regression covered by the new `step1_falls_back_to_entitlement_when_ticket_string_rebuilt` test; `join_pipeline_tests` 10/10 green locally.
- Follow-up: consider folding the exact ticket string into `SpaceInvite` (or a spec note in `specs/ticket-lifecycle.md` on the claim lookup key) so the wire format and docs agree — Behavior-Changed: yes (claim accepts rebuilt ticket strings).

## 2026-10-23 — fix: grant validity, remote-claim Cedar enforcement, doc-sync resume

- Scope: packages/backend/src (ticket_policy, peer_service, share_service, entitlement_claim, join_pipeline, lib), packages/backend/tests, specs/authorization.md, .gitignore
- Why lightweight: Reliability and authorization-correctness fixes driven by live e2e debugging plus one audited finding (SEC-004). Three behavioral fixes in one coherent change: (1) expiry sweeps and the owner-side sync gate now evaluate temporal validity only — use-count exhaustion was misread as expiry and killed every default join's grant within seconds; (2) the remote entitlement-claim ALPN now enforces the same Cedar policy as the local join path (expiry, max-uses, spent-ticket denial); (3) live doc sync is resumed at startup so a joiner restart no longer freezes its doc replica. Regression tests cover all three.
- Risk check: Full gate green (356/356 incl. 3 new integration tests: claim-after-expiry denied, claim-beyond-max-uses denied, joiner restart resumes sync). specs/authorization.md updated to match the enforced semantics. .gitignore gains core.* (audit finding SEC-007).
- Follow-up: none — this commit also carries the SEC-005/006 hardening (blob auth deny-by-default with startup index rebuild, serialized remote claim) and the test-harness persistent node identity that the deny made necessary; their scopes are recorded in the commit message.

## 2026-10-23 — Story 63 reconciliation (IROH_BIND_PORT artifact alignment)

- Scope: requirements/[User-story-63]iroh-udp-bind-port-pinning.md
- Why lightweight: Docs-only reconciliation after the Story 63 implementation landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). The preceding implementation commit is covered by full verification: 344 backend tests passed, 7 skipped; `clippy --tests -D warnings` and `cargo fmt --check` clean.
- Follow-up: Stories 64 and 65 get the same reconciliation treatment on their stacked branches.

## 2026-10-23 — Story 64 reconciliation (persistent node identity artifact alignment)

- Scope: requirements/[User-story-64]persistent-iroh-node-id.md
- Why lightweight: Docs-only reconciliation after the Story 64 implementation landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). The preceding implementation commit is covered by full verification: 350 backend tests passed (incl. 4 new unit + 2 integration identity tests), 7 skipped; `clippy --tests -D warnings` and `cargo fmt --check` clean.
- Follow-up: Story 65 reconciliation on its stacked branch; the one-time identity change on upgrade is documented in the story's Migration Plan and `specs/endpoint-runtime.md` § "Node Identity Persistence".

## 2026-10-23 — Story 65 reconciliation (prod compose + deployment guide artifact alignment)

- Scope: requirements/[User-story-65]ghcr-image-publishing-and-prod-compose.md
- Why lightweight: Docs-only reconciliation after the Story 65 implementation landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). The preceding implementation commit is validated by a Python YAML parse of `docker-compose.prod.yml`; the documented live gate is booting the stack on the VPS against the images the existing `ci.yml` Docker Image Publish job publishes.
- Follow-up: none in-repo — the live VPS boot is the remaining gate (operator step).

## 2026-10-23 — Story 66 fix: pass `-f docker-compose.prod.yml` to compose commands

- Scope: infra/roles/kinhive/tasks/main.yml, infra/roles/kinhive/defaults/main.yml
- Why lightweight: Bugfix with a clear root cause — `docker compose` only auto-detects `compose.y[aml]`/`docker-compose.y[aml]`, so the installed `docker-compose.prod.yml` needs an explicit `-f` in the role's pull/up/ps commands. No design change.
- Risk check: Touches only the Ansible role's command lines (infra/, outside the runtime app). Root cause confirmed by the failing playbook output ("no configuration file provided: not found") after a successful GHCR login.
- Follow-up: none; the next playbook run verifies the fix end-to-end.

## 2026-10-23 — Story 66 fix: verify the Iroh UDP socket with `ss` instead of `wait_for`

- Scope: infra/roles/kinhive/tasks/main.yml
- Why lightweight: Bugfix with a clear root cause — Ansible `wait_for` probes TCP, so it can never see a QUIC/UDP socket and timed out although both hosts had `0.0.0.0:20123/20124` + `[::]` correctly bound. Replaced with an `ss -ulnH sport = :<port>` check with retries.
- Risk check: Check-only change in the Ansible role; the runtime bind was verified live (`ss` shows `backend-rs` listening on both stacks). No app/runtime files touched.
- Follow-up: none; re-run verifies end-to-end.

## 2026-10-23 — Story 66 reconciliation (Ansible deployment artifact alignment)

- Scope: requirements/[User-story-66]ansible-deployment-for-mikrus-hosts.md
- Why lightweight: Docs-only reconciliation after the Story 66 implementation and its live gate landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). Live gate evidence: playbook 24 ok / 0 failed / changed=0 on both hosts; e2e share→invite→redeem synced files; iptables INPUT byte counters proved direct QUIC (532 MB public IPv6 + 358 MB shared IPv4 vs 0.36 MB relay).
- Follow-up: two app defects surfaced by the live gate — (1) invites with `constraints` fail the entitlement claim ("ticket not issued by this node"), being fixed on branch `fix/entitlement-claim-lookup`; (2) `connectionPath` never reports direct/relay (`unknown` even mid-transfer) — candidate for a follow-up story.

## 2026-10-23 — style: drop history-narrating code comments in the claim fix

- Scope: packages/backend/src/protocol/entitlement_claim.rs, packages/backend/src/handlers/join_pipeline.rs
- Why lightweight: Comment-only cleanup per the maintainer's code-comment rule (no history narration, no redundant comments; git holds history). Zero behavior change.
- Risk check: Comments removed from two Rust files; the pre-commit unit-test and clippy gates re-verify the crate.
- Follow-up: none — the rule is recorded as a standing coding convention.
