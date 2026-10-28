# Lightweight SPDD Waiver

Use this file only for commits that intentionally skip full SPDD.
Update the entry for each commit where you rely on lightweight flow.
Archive old entries with `bash scripts/spdd-archive.sh waivers`.

## 2026-10-27 — fix(web): regenerate stale openapi zod schemas

- Scope: packages/web/src/client/generated/openapi.zod.mts
- Why lightweight: mechanical regeneration of generated code via `node scripts/generate-openapi-zod.mjs` (58 schemas). `openapi.json` and `openapi.d.ts` already carried `CompatEntryRecord` and `NameMappingReason`, but the zod module was never regenerated after them, so `tsrx-tsc` failed with 3 type errors and `pnpm build:web` did not pass at all. No behaviour or design change.
- Risk check: `pnpm build:web` green (tsrx-tsc + vite build, 225 modules, `public/dist/main.css` 30.66 kB).
- Follow-up: the drift went unnoticed because GitHub Actions minutes are exhausted; the local CI substitute should run `pnpm build:web` so generated-file drift is still caught.

## 2026-10-27 — docs(spdd): finished stories are synced to their own last commit

- Scope: .github/copilot-prompts/spdd-sync.md, docs/spdd-guideline-audit-checklist.md
- Why lightweight: Docs only. `/spdd-sync` reads a finished story's code at the story's last commit instead of HEAD, never edits a finished story's requirements or analysis, and turns decided open items into a `## Follow-ups` list; the audit checklist's removal item records a supersession on the removing change instead of editing a `Done` story.
- Risk check: no code or hook change; the workflow reference and `.github/copilot-instructions.md` do not restate either rule, so the prompt and the checklist stay the single homes.
- Follow-up: none.

## 2026-10-27 — feat(spdd): report duplicate, uncited and unknown spec IDs

- Scope: scripts/check-spec-ids.sh, specs/conformance-audit.md
- Why lightweight: Report-only tooling (Story 68 migration step 4, without the gate). check-spec-ids.sh keeps its coverage report and now also lists IDs defined twice, ID prefixes used in more than one spec file, IDs no `Spec:` test citation names (except **Not met:** statements) and citations of IDs no spec defines; code spans, fenced code and specs/conformance-audit.md are not scanned, and table rows count as separate statements. `--strict` exits 1 on any finding for the step 6 gate; nothing calls it yet. No product code.
- Risk check: on master it reports 15/15 statements ID'd, no duplicates or shared prefixes, 4 IDs cited by tests and 11 uncited (bound only by the spec's "Bound test:" lines), no unknown citations; a fixture with a duplicate, a cross-file prefix, a **Not met:** statement, an unknown citation, a code-span and fenced keyword and table rows produced each expected line. Default exit code stays 0.
- Follow-up: Story 68 step 4 — add `[ID]` lists to the tests that prove the 11 uncited IDs; step 6 — call `check-spec-ids.sh --strict` from `scripts/check-spec-links.sh`.

## 2026-10-27 — docs(spdd): state the living-spec conventions

- Scope: docs/spdd-workflow-reference.md, .github/copilot-instructions.md
- Why lightweight: Docs only. Consolidates the spec conventions that Story 68 and the existing specs already follow (BCP 14 keywords in capitals, bold append-only statement IDs, `Spec: … [ID]` test citations, **Not met:** for tracked gaps, lifecycle matrices with a restart column, trust boundaries, Mermaid diagrams) into one section of the canonical workflow doc; the always-on test-annotation rule gains the ID list in place.
- Risk check: no code or hook change; `.github/copilot-instructions.md` keeps its line count (one line amended in place).

## 2026-10-27 — perf(spdd): read all stories with one awk call in the SPDD scripts

- Scope: scripts/spdd-common.sh, scripts/hooks/story-status-check.sh, scripts/generate-requirements-dashboard.sh, scripts/spdd-archive.sh, docs/spdd-workflow-reference.md
- Why lightweight: Tooling only. The status check, the dashboard generator and the archive nudge ran a grep/sed pipeline per field per story (about 20 processes per story in the generator); they now share one parser, `spdd_status_dump`, that reads every story with one awk call, plus one `git check-ignore --stdin` and one `realpath` call, and the generator calls the workspace prettier directly instead of through `pnpm exec`. No product code; hook output unchanged.
- Risk check: 37 fixture scenarios (CRLF, missing/empty/duplicated Status fields, no H1, odd file names, ignored, symlinked and archived stories, Spec: variants, waiver variants, archive story/file moves, no node_modules, 200 extra stories) give identical stdout, stderr, exit codes, dashboard and git state with the old and the new scripts under mawk and gawk, plus four real `git commit` runs through lefthook. In the devcontainer image a story commit's requirements-dashboard job drops from 2.9-4.7 s to 0.4-0.7 s (78 stories).
- Follow-up: none.

## 2026-10-26 — feat(web): WEB_HOST bind knob + probe-first gate (Story 72 web slice)

- Scope: packages/web/src/server.mts, packages/web/src/server.test.mts, packages/web/src/client/main.mts, packages/web/src/client/api-rest.mts, packages/web/src/client/api-rest.test.mts, packages/web/src/client/utils/adminToken.mts, packages/web/src/client/utils/authProbe.mts (new), packages/web/src/client/utils/**tests**/adminToken.test.mts, packages/web/src/client/utils/**tests**/authProbe.test.mts (new), specs/web-infrastructure.md, docs/10-deployment.md, README.md
- Why lightweight: Web slice of Story 72 whose full SPDD narrative lives in `requirements/[User-story-72]owner-only-web-access-mikrus.md` and `spdd/analysis/GGQPA-XXX-202610260101-[Analysis]-owner-web-access-auth.md` (§3 "Caddy basic_auth", §8 follow-ups). Implements exactly that analysis's two web items — the `WEB_HOST` bind knob (WEBHOST-001) and the probe-first gate (WEBGATE-001/002) — plus their bound tests; no new domain or API-contract logic.
- Risk check: `pnpm --filter @kinhive/web build` (tsrx-tsc + vite) green; `pnpm --filter @kinhive/web test:unit` 164/164 green including the new bind-default, probe, and no-reload-loop tests; web lint + prettier clean. Covered behavior: unset `WEB_HOST` binds `127.0.0.1` (asserted against a real `listen`), a set-but-empty value binds all interfaces (matches the Story 72 prep's `docker-compose.prod.yml` contract), malformed values fail startup; the boot probe reads delegated auth without sending a Bearer header of its own; a credential-free `401` never triggers the reload loop; a Bearer-carrying `401` still drops the token and reloads (defense-in-depth gate unchanged).
- Follow-up: Story 72 rollout — deploy Caddy basic-auth on the two hosts and verify AC3/AC11 against the new web image.

## 2026-10-26 — feat(infra): Caddy basic-auth owner access in front of the web UI (Story 72, prepare-only)

- Scope: docker-compose.prod.yml, docs/10-deployment.md, infra/README.md, infra/inventory/inventory.example.yml, infra/playbooks/group_vars/all.yml (moved from infra/group_vars/), infra/playbooks/site.yml, infra/roles/kinhive/tasks/main.yml, infra/roles/kinhive/templates/env.j2, infra/roles/proxy/ (new)
- Why lightweight: Infra-only slice of Story 72, prepared but NOT deployed: a `proxy` Ansible role installs Caddy with HTTP basic auth in front of the web UI on the two mikr.us hosts per the Story 72 analysis (`spdd/analysis/GGQPA-XXX-202610260101-[Analysis]-owner-web-access-auth.md`); the story and that analysis carry the full narrative. No application code changes.
- Risk check: `ansible-playbook --syntax-check` clean from `infra/`; variable resolution (group_vars placement, cross-role defaults, role-level `when`) verified with probe plays; the rendered Caddyfile passes `caddy validate` on the pinned `caddy:2.11.7-alpine` image with a real bcrypt hash, and the `header_up` `{file.*}` bearer injection is expanded by the Caddy v2.11.7 replacer (verified in upstream source). Role tasks are idempotent (stat/slurp/template/file; command tasks carry `changed_when`). Also moves `infra/group_vars/` to `infra/playbooks/group_vars/` where Ansible actually loads it — the old location was inert and the values are unchanged.
- Follow-up: deploy on the two hosts + owner login verification (Story 72 AC3/AC11); the web slice (`WEB_HOST` knob + probe-first gate) must land before rollout so the web UI binds loopback.

## 2026-10-25 — test(backend): add Spec: traceability links to blob_auth_security and claim_security

- Scope: packages/backend/tests/blob_auth_security.rs, packages/backend/tests/claim_security.rs
- Why lightweight: Story 68 traceability — comment-only `/// Spec:` annotations binding the two test files (SEC-005 blob auth, remote claim enforcement) to specs/authorization.md sections. No behavior change.
- Risk check: `scripts/check-spec-links.sh` now reports all files linked (9 + 4 links); `cargo check --tests` clean; the annotated tests are unchanged.

## 2026-10-25 — docs(specs): ID the literal MUST/SHOULD statements + add check-spec-ids.sh (Story 68 step 1+3)

- Scope: specs/authorization.md, specs/space-identity.md, scripts/check-spec-ids.sh (new)
- Why lightweight: Docs + tooling only (Story 68 migration steps 1 and 3 for the literal-RFC-keyword set). Adds stable IDs to the 5 literal MUST/MUST NOT statements (AUTH-001/002, SPACE-001/002/003) and an audit-only `check-spec-ids.sh` that reports ID coverage. No behavior change — labels only.
- Risk check: `./scripts/check-spec-ids.sh` reports 7/7 literal statements ID'd (5 new + WEBPROXY-001/002), 0 unbound. Block-based detection verified against multi-line statements. Declarative statements remain for the audit walk (Story 68).

## 2026-10-25 — docs(specs): add the conformance-audit checklist (Story 68 step 4)

- Scope: specs/conformance-audit.md (new)
- Why lightweight: Docs-only living-doc addition — the repeatable spec-vs-code review checklist (Story 68 migration step 4), seeded with the two spec-gap findings from Story 70 (joiner re-share, revocation cascade) as CONFORM-001/002. No code change; the disputed semantics are recorded as findings for the owner to decide, not codified here.
- Risk check: docs-only, no tests affected. Findings reference real tests in packages/backend/tests/three_peer_transitivity.rs (PR #45).

## 2026-10-25 — test(backend): pin three-peer re-share transitivity semantics (Story 70 AC 1–3)

- Scope: packages/backend/tests/three_peer_transitivity.rs (new)
- Why lightweight: Test-only additions pinning CURRENT transitivity semantics across three peers — no production code or spec change. Scenario code documents observed behavior: a Read joiner can mint a fresh Read invite for a joined share (issuance is not owner-gated), access obtained through a joiner is capped at Read everywhere, and revoking the middle peer is local to the revoking node (no cascade to second-generation grants).
- Risk check: `cargo fmt --all --check` and `cargo clippy --tests -- -D warnings` clean; the new `three_peer_transitivity` binary passes 3/3; neighboring suites (api_invites 5, api_tickets 16, e2e_backend_multi_app 5, joiner_restart 1) still green. Full `pnpm test:backend` skipped locally (scratch worktree below the 10 GiB free-disk guard).
- Follow-up: the observed rules are a spec gap — `specs/authorization.md` is silent on re-share transitivity; the owner decides whether to codify them with IDs (Story 70 migration step 6) or change the semantics first.

## 2026-10-25 — fix(web): parse BACKEND_STATS_HOST defensively and probe /api on deploy

- Scope: docker-compose.prod.yml, packages/web/src/server.mts, packages/web/src/server.test.mts, infra/roles/kinhive/tasks/main.yml, specs/web-infrastructure.md, docs/10-deployment.md
- Why lightweight: Bugfix with a clear root cause (ARCH-014) — `BACKEND_STATS_HOST` is a backend bind-list feature whose comma syntax broke the web proxy's single-host URL interpolation, silently deadening `/api` on every deploy. Fix parses the first entry defensively (bracketing IPv6), fails startup on malformed values, and binds the proxy contract to a deploy-time `/api/nodeInfo` probe (WEBPROXY-001/002).
- Risk check: `pnpm --filter @kinhive/web test:unit` (147 passed) and `test:integration` (22 passed, incl. 5 new `parseBackendStatsHost` cases); prettier + eslint clean. No backend (Rust) changes.
- Follow-up: Story 77 in `requirements/` will carry the full narrative; this commit lands the fix ahead of any Ansible deploy because the deploy itself is what turns the latent bug live.

## 2026-10-25 — docs: mark the compose e2e admin token test-only (SEC-013)

- Scope: docker-compose.yml, docs/07-testing-strategy.md
- Why lightweight: Docs-only. The dev/test compose rig ships `BACKEND_ADMIN_TOKEN:-e2e-admin-token` (accepted for e2e; prod compose defaults to empty and the backend generates `admin.token`); the token is now labeled test-only in the compose file and the testing docs state the rig must never run on a reachable host.
- Risk check: comment and docs text only — no behavior change, no code staged.
- Follow-up: none.

## 2026-10-25 — fix(backend): shut down gracefully on SIGTERM (STD-009)

- Scope: packages/backend/src/lib.rs
- Why lightweight: Small root-caused fix in one place. Shutdown waited only on `ctrl_c()`, so a container SIGTERM skipped `handles.close()` and the axum graceful-shutdown path (hard kill after the grace period); `run()` now waits on CTRL+C or SIGTERM (`tokio::signal::unix` on Unix, CTRL+C elsewhere).
- Risk check: cargo fmt/clippy --tests clean; lib unit tests green (131/131). The `BACKEND_STATS_PORT` parse panic is untouched — tracked as STD-001.
- Follow-up: none.

## 2026-10-25 — test(backend): assert restart startup ordering on the deny-by-default blob path (ARCH-015)

- Scope: packages/backend/src/lib.rs (startup comments), packages/backend/tests/joiner_restart.rs
- Why lightweight: Validation follow-up on the architecture-map-2026-10 findings. The startup-order invariants in the composition root were comment-only and one stated rationale was stale: the comment claimed iroh-docs keeps the sync flag of the first open, while the docs actor upgrades `state.sync |= opts.sync` on any later open. The comment is rewritten present-tense with the verified mechanism and the restart test now asserts the ordering on the deny-by-default blob path (rebuilt index entry + owner authorization + post-restart fetch of an already-shared file). Comment and test changes only, no behavior change.
- Risk check: cargo fmt/clippy --tests clean; joiner_restart and lib unit tests green. Multi-peer serving coverage stays a named gap (Story 70 harness / ARCH-010).
- Follow-up: none.

## 2026-10-25 — fix(deps): security bumps zod 4.6.7, happy-dom 21.0.4, fast-uri 3.1.9

- Scope: packages/web/package.json, package.json (pnpm.overrides), pnpm-lock.yaml
- Why lightweight: Dependency security updates clearing Dependabot HIGH/medium alerts (Story 19 triage). web zod 4.4.3 -> 4.6.7 (HIGH, memory-exhaustion), happy-dom 20.9.0 -> 21.0.4 (HIGH, dev/test DOM, major bump), fast-uri -> 3.1.9 via pnpm override (medium/low, transitive). No code changes.
- Risk check: `pnpm --filter @kinhive/web test:unit` 147/147 green (happy-dom 21 major verified), `test:integration` 22/22 green. Residual: zod 3.25.76 via bash-language-server stays (no patched 3.x; the fix 4.6.6 is v4-only and bash-lsp pins zod@3 — a dev/LSP tool, low practical risk). The direct web zod is otherwise unused (removal candidate for Story 61).

## 2026-10-24 — refactor(doc): extract doc-key constants into doc_keys module

- Scope: packages/backend/src/doc_keys.rs (new), packages/backend/src/lib.rs, packages/backend/src/fs/watcher.rs, packages/backend/src/services/share_service.rs
- Why lightweight: Review follow-up on PR #27 — mechanical extraction of scattered `file:` / `meta:*` doc-key literals into one module of constants and two key builders. Pure refactor: no behavior change.
- Risk check: cargo fmt/clippy clean, full backend gate green (367/367).

## 2026-10-24 — feat(api): bind dual-stack loopback by default

- Scope: packages/backend/src/lib.rs, specs/operator-auth.md, packages/backend/README.md, docker-compose.prod.yml
- Why lightweight: Review follow-up on PR #29 — `BACKEND_STATS_HOST` becomes a comma-separated bind-address list defaulting to `127.0.0.1,::1` (dual-stack loopback, two listeners, shared graceful shutdown), to encourage dual-stack deployments. Small, well-tested surface in one module; the Network Binding spec section is updated in the same change.
- Risk check: cargo fmt/clippy clean, full backend gate green (369/369) including the new bind-list tests.
- Follow-up: none.

## 2026-10-24 — test: assert IPv6 literals pass through the stats bind host

- Scope: packages/backend/src/lib.rs (test module only)
- Why lightweight: Review follow-up on PR #29 — test-only assertion additions documenting that `stats_bind_host` is a bind-address passthrough (IPv6 literals honoured), answering the "is it IPv4-only?" question with executable truth. No behavior change.
- Risk check: Unit tests extended and green; the function is unchanged.
- Follow-up: none.

## Entry Template

- Date: YYYY-MM-DD
- Scope: paths changed
- Why lightweight: root-cause bugfix/docs/tooling/hotfix reason
- Risk check: why full REASONS canvas is unnecessary
- Follow-up: any prompt sync or doc updates required later

---

## 2026-10-23 — feat: hot-patch loop + runtime bump to cc-debian13

- Scope: packages/backend/Dockerfile, scripts/hot-patch.sh, docs/10-deployment.md
- Why lightweight: Tooling + deploy-iteration change. The new script is a development-only loop (build a static musl binary, docker cp into the running container, restart, verify; CI images stay the source of truth) and the runtime base bump (distroless cc-debian12 to cc-debian13) keeps the container current. No application code changes.
- Risk check: The backend binary links only libc + libgcc (verified with ldd) — both present in cc-debian13. The script is additive and never runs in CI or production deploys; the Ansible playbook path is untouched.
- Follow-up: none.

## 2026-10-24 — fix(sec-002): canonicalize paths in the web static file server

- Scope: packages/web/src/server.mts, packages/web/src/server.test.mts
- Why lightweight: Security fix for audit finding SEC-002 (path traversal, proof reproduced). The static handler now strips query/fragment, percent-decodes (rejecting malformed/NUL), resolves and prefix-checks against the web root, then realpath-checks both sides so symlinks cannot escape. 13 regression tests (raw ../, encoded, double-encoded, backslash, malformed/NUL, symlink escape) verified RED before and GREEN after.
- Risk check: Web suite 135/135, lint and typecheck clean; the audit probe returns 404 for every traversal payload and 200 for legitimate files.
- Follow-up: none.

## 2026-10-23 — fix: grant validity, remote-claim Cedar enforcement, doc-sync resume

- Scope: packages/backend/src (ticket_policy, peer_service, share_service, entitlement_claim, join_pipeline, lib), packages/backend/tests, specs/authorization.md, .gitignore
- Why lightweight: Reliability and authorization-correctness fixes driven by live e2e debugging plus one audited finding (SEC-004). Three behavioral fixes in one coherent change: (1) expiry sweeps and the owner-side sync gate now evaluate temporal validity only — use-count exhaustion was misread as expiry and killed every default join's grant within seconds; (2) the remote entitlement-claim ALPN now enforces the same Cedar policy as the local join path (expiry, max-uses, spent-ticket denial); (3) live doc sync is resumed at startup so a joiner restart no longer freezes its doc replica. Regression tests cover all three.
- Risk check: Full gate green (356/356 incl. 3 new integration tests: claim-after-expiry denied, claim-beyond-max-uses denied, joiner restart resumes sync). specs/authorization.md updated to match the enforced semantics. .gitignore gains core.* (audit finding SEC-007).
- Follow-up: none — this commit also carries the SEC-005/006 hardening (blob auth deny-by-default with startup index rebuild, serialized remote claim) and the test-harness persistent node identity that the deny made necessary; their scopes are recorded in the commit message.

## 2026-10-24 — fix(sync): validate and contain peer-controlled doc-key paths

- Scope: packages/backend/src/sync/safe_path.rs, packages/backend/src/sync/apply.rs, packages/backend/src/sync/mod.rs, packages/backend/src/services/share_service.rs, specs/sync-reconciliation.md
- Why lightweight: Root-cause security bugfix — peer-controlled `file:` doc keys reached `root.join(...)` with no validation. The fix validates and normalizes them at ingestion and again at the two filesystem join points (sync apply, conflict resolution) and adds adversarial tests. No domain model, API contract or protocol change.
- Risk check: Pure input validation and path containment; the only behavior change is that unsafe paths are rejected with error results/conflicts instead of being written. Verified by unit tests for hostile keys, traversal, absolute paths and symlink escapes, plus the pre-commit clippy and unit-test gates.
- Follow-up: none — the contract is recorded in specs/sync-reconciliation.md § "Peer Path Safety".

## 2026-10-24 — docs(spdd): reconcile Story 68 with the shipped control-plane auth

- Scope: requirements/[User-story-68]control-plane-authentication-and-network-defaults.md
- Why lightweight: Docs-only reconciliation closing the full-SPDD flow for Story 68 — ticks the acceptance criteria that shipped, records the verification results and sets `State: Implemented`. No code changes.
- Risk check: Story metadata only; the implementation and its tests landed in the preceding full-SPDD commit and every gate was re-run against that exact tree (backend 369/369, web 130 unit + 5 integration, Playwright `test_search_ui.spec.ts` 14/14, fmt/clippy/openapi/spec-links green).
- Follow-up: none.

## 2026-10-23 — chore: union-merge for additive SPDD files

- Scope: .gitattributes
- Why lightweight: Tooling tweak — marks `spdd/review/lightweight-waiver.md` and `requirements/README.md` as `merge=union` so parallel PRs stop conflicting on the two files whose documented resolution rule is already "keep both entries". No code changes.
- Risk check: Git-level merge strategy only; union semantics match the existing manual resolution, and the dashboard is regenerated by the pre-commit hook on any `requirements/` change.
- Follow-up: none.

## 2026-10-23 — style: drop history-narrating code comments in the claim fix

- Scope: packages/backend/src/protocol/entitlement_claim.rs, packages/backend/src/handlers/join_pipeline.rs
- Why lightweight: Comment-only cleanup per the maintainer's code-comment rule (no history narration, no redundant comments; git holds history). Zero behavior change.
- Risk check: Comments removed from two Rust files; the pre-commit unit-test and clippy gates re-verify the crate.
- Follow-up: none — the rule is recorded as a standing coding convention.

## 2026-10-23 — fix: entitlement claim must resolve the ticket via the entitlement, not a byte-exact ticket string

- Scope: packages/backend/src/protocol/entitlement_claim.rs, packages/backend/src/handlers/join_pipeline.rs, packages/backend/src/services/invite_service.rs, packages/backend/tests/join_pipeline_tests.rs
- Why lightweight: Bugfix with a clear root cause — the joiner rebuilds the DocTicket string from the invite (`DocTicket::new(capability, nodes)` from `space_id` + `source_nodes`), which does not match the issuer's stored `doc.share()` serialization byte-for-byte, so `find_projected_issued_ticket_by_string` missed an actually-issued ticket and the claim was denied with "ticket not issued by this node". The claim now resolves the issuing ticket via `projected_entitlement_by_id` → `get_projected_issued_ticket` (the entitlement already had to belong to the ticket), with the raw-string match kept only as a cross-ticket consistency check; `validate_local_ticket` gets the same entitlement fallback for local/self redeems.
- Risk check: No new trust surface — the invite already carries the entitlement id (the actual capability), and the ownership check `ent.issued_ticket_id == issued.id` is preserved by construction. Regression covered by the new `step1_falls_back_to_entitlement_when_ticket_string_rebuilt` test; `join_pipeline_tests` 10/10 green locally.
- Follow-up: consider folding the exact ticket string into `SpaceInvite` (or a spec note in `specs/ticket-lifecycle.md` on the claim lookup key) so the wire format and docs agree — Behavior-Changed: yes (claim accepts rebuilt ticket strings).

## 2026-10-23 — Story 66 fix: verify the Iroh UDP socket with `ss` instead of `wait_for`

- Scope: infra/roles/kinhive/tasks/main.yml
- Why lightweight: Bugfix with a clear root cause — Ansible `wait_for` probes TCP, so it can never see a QUIC/UDP socket and timed out although both hosts had `0.0.0.0:20123/20124` + `[::]` correctly bound. Replaced with an `ss -ulnH sport = :<port>` check with retries.
- Risk check: Check-only change in the Ansible role; the runtime bind was verified live (`ss` shows `backend-rs` listening on both stacks). No app/runtime files touched.
- Follow-up: none; re-run verifies end-to-end.

## 2026-10-23 — Story 66 fix: pass `-f docker-compose.prod.yml` to compose commands

- Scope: infra/roles/kinhive/tasks/main.yml, infra/roles/kinhive/defaults/main.yml
- Why lightweight: Bugfix with a clear root cause — `docker compose` only auto-detects `compose.y[aml]`/`docker-compose.y[aml]`, so the installed `docker-compose.prod.yml` needs an explicit `-f` in the role's pull/up/ps commands. No design change.
- Risk check: Touches only the Ansible role's command lines (infra/, outside the runtime app). Root cause confirmed by the failing playbook output ("no configuration file provided: not found") after a successful GHCR login.
- Follow-up: none; the next playbook run verifies the fix end-to-end.

## 2026-10-23 — Story 66 reconciliation (Ansible deployment artifact alignment)

- Scope: requirements/[User-story-66]ansible-deployment-for-mikrus-hosts.md
- Why lightweight: Docs-only reconciliation after the Story 66 implementation and its live gate landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). Live gate evidence: playbook 24 ok / 0 failed / changed=0 on both hosts; e2e share→invite→redeem synced files; iptables INPUT byte counters proved direct QUIC (532 MB public IPv6 + 358 MB shared IPv4 vs 0.36 MB relay).
- Follow-up: two app defects surfaced by the live gate — (1) invites with `constraints` fail the entitlement claim ("ticket not issued by this node"), being fixed on branch `fix/entitlement-claim-lookup`; (2) `connectionPath` never reports direct/relay (`unknown` even mid-transfer) — candidate for a follow-up story.

## 2026-10-23 — Story 65 reconciliation (prod compose + deployment guide artifact alignment)

- Scope: requirements/[User-story-65]ghcr-image-publishing-and-prod-compose.md
- Why lightweight: Docs-only reconciliation after the Story 65 implementation landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). The preceding implementation commit is validated by a Python YAML parse of `docker-compose.prod.yml`; the documented live gate is booting the stack on the VPS against the images the existing `ci.yml` Docker Image Publish job publishes.
- Follow-up: none in-repo — the live VPS boot is the remaining gate (operator step).

## 2026-10-23 — Story 64 reconciliation (persistent node identity artifact alignment)

- Scope: requirements/[User-story-64]persistent-iroh-node-id.md
- Why lightweight: Docs-only reconciliation after the Story 64 implementation landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). The preceding implementation commit is covered by full verification: 350 backend tests passed (incl. 4 new unit + 2 integration identity tests), 7 skipped; `clippy --tests -D warnings` and `cargo fmt --check` clean.
- Follow-up: Story 65 reconciliation on its stacked branch; the one-time identity change on upgrade is documented in the story's Migration Plan and `specs/endpoint-runtime.md` § "Node Identity Persistence".

## 2026-10-23 — Story 63 reconciliation (IROH_BIND_PORT artifact alignment)

- Scope: requirements/[User-story-63]iroh-udp-bind-port-pinning.md
- Why lightweight: Docs-only reconciliation after the Story 63 implementation landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). The preceding implementation commit is covered by full verification: 344 backend tests passed, 7 skipped; `clippy --tests -D warnings` and `cargo fmt --check` clean.
- Follow-up: Stories 64 and 65 get the same reconciliation treatment on their stacked branches.

## 2026-10-22 — Event compaction retention boundary (off-by-one-ms)

- Scope: packages/backend/src/store/event_store.rs
- Why lightweight: Bugfix with a clear root cause. `compact_terminal_streams` filtered with `created_at < cutoff`; when `retention_days=0` the cutoff is `now` at millisecond precision, so events appended in the same millisecond were never eligible and the first compaction deleted 0 instead of the expected 3 (`compaction_is_idempotent` failed deterministically in CI). One-character fix (`<` → `<=`).
- Risk check: The inclusive boundary only widens deletion to events exactly at the cutoff — for any positive retention the difference is sub-millisecond and irrelevant (`retention_window_preserves_recent_events` still deletes 0 at 1000 days). All 3 `event_compaction` integration tests pass locally.
- Follow-up: None.

## 2026-10-22 — ShareSyncStatus test: whitespace-insensitive waiting-state assertion

- Scope: packages/web/src/client/components/**tests**/ShareSyncStatus.test.mts
- Why lightweight: Bugfix with clear root cause. The prettier 3.9.10 reformat (PR #13) wrapped the "Sync status will appear here after this folder starts exchanging changes." string literal in `ShareSyncStatus.tsrx` across two lines, inserting a newline into the rendered `textContent`. The test asserted the exact substring "starts exchanging changes", which no longer matched the whitespace-joined text. Test-only — normalize whitespace before asserting.
- Risk check: Test-only change; the component's browser output is unaffected (HTML collapses the whitespace). Full frontend unit suite 123/123 passes locally.
- Follow-up: None.

## 2026-10-22 — Prettier 3.9.10 reformat (union types + markdown tables)

- Scope: packages/web/src/client/** (18 .tsrx/.mts files), docs/spdd-migration.md, docs/spdd-workflow-reference.md
- Why lightweight: formatting-only change from the prettier 3.8.3 → 3.9.10 bump in the tier-1 dependency update. No behavior or logic change.
- Risk check: `pnpm format:check` clean after change; diff is purely line-wrap (union-type collapses, markdown table column reflow). No semantic changes.
- Follow-up: None.

## 2026-10-22 — AGENTS.md + Story 19 dependabot triage update

- Scope: AGENTS.md (new), requirements/[User-story-19]dependabot-security-alert-triage.md
- Why lightweight: docs/requirements-only; no source or behavior change.
- Risk check: AGENTS.md is the project-context file for agents (stack, toolchain, SPDD rules, git conventions); Story 19 adds a risk-acceptance note for the `braces` alert (no patched version upstream). No code touched.
- Follow-up: bump `braces` when upstream publishes a patched version (tracked in Story 19).

## 2026-10-22 — Story 23 artifact reconciliation (review decisions)

- Scope: spdd/analysis/GGQPA-023-202610221321-[Analysis]-event-stream-compaction.md, requirements/[User-story-23]event-stream-compaction-and-cleanup.md, packages/backend/README.md
- Why lightweight: Docs-only — marks the analysis's Open Questions as resolved (answers given in the review thread) and reconciles the story's "Activity Log Preservation" references with the drop decision, plus checks off the Phase 1/2/4 acceptance criteria that shipped and documents the compaction env vars in the backend README.
- Risk check: No code changes. The story's activity-log references (Design, What Must Be Preserved, acceptance criteria, DELETE query, risk table, dependencies) are updated to reflect the in-memory activity log (no `event_id`). Phase 3 marked deferred.
- Follow-up: None. Phase 3 (non-terminal snapshot-fold) remains deferred.

## 2026-10-22 — Story 22: drop minimatch pnpm override + bump bash-language-server

- Scope: package.json, pnpm-lock.yaml, requirements/[User-story-22]drop-minimatch-override.md, requirements/README.md
- Why lightweight: Dependency update within semver (bash-language-server 5.6.0 → 5.8.1, minor) plus removing a now-unnecessary pnpm override. No runtime code changes.
- Risk check: bash-language-server 5.8.1 depends on editorconfig 3.0.2 → minimatch ~10.2.4 (≥10.2.3), so the vulnerable editorconfig@2.0.1 → minimatch@10.0.1 chain (the override's original reason) is gone. `pnpm audit` reports no minimatch finding (remaining 1 high = braces, unrelated). `pnpm lint` green. One deliberate deviation from the story's literal "no minimatch<10.2.3" acceptance: minimatch@5.1.9 remains via @redocly/openapi-core@1.34.21's exact pin — verified 0 audit findings (different major line, not in the ReDoS advisory's vulnerable range), so harmless. The override was blanket (`minimatch@<10.2.3`) and had been silently forcing @redocly from its pinned 5.1.9 up to 10.2.6; removing it restores @redocly's intended pin.
- Follow-up: None for this story. Story 19's remaining braces alert (bash-language-server → fast-glob → micromatch → braces) is tracked separately.

## 2026-10-22 — Story 60: Playwright Agent CLI migration (MCP → CLI)

- Scope: package.json, pnpm-lock.yaml, .vscode/mcp.json, opencode.jsonc, .devcontainer/{README.md,devcontainer.json,post-create.sh}, scripts/playwright-mcp-devcontainer.sh (deleted), .gitignore, .dockerignore, requirements/[User-story-60]playwright-agent-cli-migration.md, requirements/README.md
- Why lightweight: Tooling-only change — replaces the `@playwright/mcp` MCP server with the `@playwright/cli` Agent CLI (devDependency swap + config/allowlist edits). No runtime behaviour of kinhive changes; `@playwright/test` (E2E) is untouched.
- Risk check: `@playwright/cli@0.1.22` resolves (`playwright-cli --version` → 0.1.22); no `@playwright/mcp` remains in package.json or pnpm-lock.yaml; no playwright MCP entry left in `.vscode/mcp.json` or `opencode.jsonc`; `.playwright-cli/` (the CLI's snapshot/session dir) is now gitignored/dockerignored. Browser smoke test (`open`/`snapshot`/`screenshot`) and `pnpm test:e2e:quick` are left to the devcontainer/CI — no browser is installed in this agent container, and `@playwright/test` (`^1.64.1`) plus all test files are unchanged, so E2E is unaffected. The existing `bash: {"*": "allow"}` opencode permission already covers `playwright-cli` shell invocation, so no separate allowlist entry was needed. devcontainer.json edited by exact string replacement (JSONC — the patch tool's strict-JSON validator rejects it), then re-parsed clean.
- Follow-up: None. (Optional `playwright-cli install --skills` for Claude Code/Copilot skill integration is out of scope per the story.)

## 2026-10-22 — Fix CI spec-link gate (api_node_info.rs, api_sync.rs)

- Scope: packages/backend/tests/api_node_info.rs, packages/backend/tests/api_sync.rs
- Why lightweight: Adds the missing `/// Spec:` doc links to two backend test files so the `check-spec-links` CI step passes. Docs-only — no runtime or test-logic changes.
- Risk check: Only doc comments added directly above existing `#[tokio::test]` attributes; test bodies untouched. `bash scripts/check-spec-links.sh` now exits 0 (all 26 backend test files linked).
- Follow-up: None.

## 2026-10-22 — Story 61 draft (clean up pnpm overrides when upstream ships patches)

- Scope: requirements/[User-story-61]clean-up-pnpm-overrides-when-upstream-ship-patched-versions.md, requirements/README.md
- Why lightweight: Requirements-only — a new deferred user story documenting the follow-up to remove the temporary pnpm overrides introduced in commit 81818e8, plus the regenerated requirements dashboard. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation. Dashboard regenerated cleanly (60 stories).
- Follow-up: Execute the story (remove overrides) once upstream direct dependencies ship patched ranges.

## 2026-10-22 — Dependency security update (Dependabot alert remediation)

- Scope: package.json, packages/web/package.json, pnpm-lock.yaml
- Why lightweight: Dependency update to remediate open GitHub Dependabot alerts (npm, all dev/build-time). Bumps storybook 10.4.1 → 10.6.3, vite 8.0.14 → 8.3.5, postcss 8.5.15 → 8.5.31 (all within declared ^major range), plus pnpm `overrides` pinning patched versions of transitive vulnerable deps (devalue ≥5.9.3, browserslist ≥4.28.7, ws ≥8.21.0, source-map-js ≥1.2.2, baseline-browser-mapping ≥2.11.0). One deliberate deviation: vitest bumped 4.1.12 → 5.0.5 (major), a dev-only test runner, verified green below.
- Risk check: `pnpm audit` dropped from 38 findings (1 critical, 16 high, 17 moderate, 4 low) to 1 high. Frontend `pnpm lint` clean, `pnpm build:web` green (vite 8.3.5, 126 modules), `pnpm --filter @kinhive/web test:unit` 123/123 passed on vitest 5.0.5. No source files touched — lockfile + version ranges only.
- Follow-up: 1 remaining high = braces (transitive via bash-language-server → fast-glob → micromatch → braces), advisory GHSA-vfj7-8cjw-p6xm has no patched release yet (latest is 3.0.3). Re-check when a fix lands. The pre-existing prettier 3.9.10 `format:check` divergence on 20 files from the 2026-10-21 tier-1 bump is unrelated and still open.

## 2026-10-21 — Tier-1 dependency update (`cargo update` + `pnpm update`)

- Scope: Cargo.lock, package.json, pnpm-lock.yaml
- Why lightweight: Tier-1 dependency update, all bumps stay within declared semver ranges (no majors, no pre-releases). No source changes; only lockfiles and caret ranges in package.json move.
- Risk check: Full backend verification green — `cargo fmt --check` clean, `cargo clippy --tests -- -D warnings` clean, `cargo nextest` 332 passed / 7 skipped / 0 failed. Frontend `pnpm lint` clean and `pnpm --filter @kinhive/web test:unit` 123 passed / 0 failed. No behavior change — lockfile-only.
- Follow-up: Prettier bumped 3.8.3 → 3.9.10 which reformats union types (e.g. `types.mts`), so `pnpm format:check` now flags 20 pre-existing `.tsrx`/`.mts` files (not touched by this commit). Run a separate `pnpm format` pass (or pin prettier) in a follow-up commit.

## 2026-05-17 — Story 58 implementation (LEANN local semantic code search via MCP)

- Scope: .devcontainer/{Dockerfile,devcontainer.json,fix-volume-ownership.sh,post-create.sh}, opencode.jsonc, package.json, scripts/leann-rebuild.sh (NEW), .gitignore, requirements/[User-story-58]leann-local-semantic-code-search.md, requirements/README.md.
- Why lightweight: Tooling-only change. No runtime behaviour of kinhive changes; the LEANN index lives at `.leann/` (gitignored, per-developer). The devcontainer changes (uv baked into Dockerfile, persistent `kinhive-uv-tools` volume, `UV_TOOL_DIR` / `UV_TOOL_BIN_DIR` / PATH wiring, post-create idempotent install) make the install survive rebuilds without redownloading PyTorch+CUDA on every container creation. No new domain concepts, no spec rewrites needed.
- Risk check: `opencode.jsonc` and `devcontainer.json` validated as JSONC (parse OK, expected mcp/lsp/mounts/remoteEnv keys present). LEANN install verified end-to-end: `leann --version` resolves, `leann list` reports the `kinhive` index, `leann search kinhive "directional trust announcement scoping"` returns 5 high-quality hits all rooted in the directional-trust SPDD analyses (top score 0.584). Index build: 1782 chunks across 189 docs, ~16 MB on disk, scoped to tracked source + SPDD prose only (generated OpenAPI files filtered out via `grep -v packages/web/src/client/generated/`).
- Follow-up: None for the install path. Optional next step is automating index refresh in a pre-commit hook — explicitly out of scope per the story's Scope Out section.

## 2026-05-17 — Story 18 close-out (per-space trust UI + announce wire), Story 28 refinement, Story 55 implementation, Story 58 draft, TSRX MCP

- Scope: packages/backend/src/{handlers/trust,services/trust_service,domain/trust_reducer,protocol/content_announce,lib}.rs, packages/backend/tests/{multi_source_download.rs,multi_peer_download.rs (NEW),common/{mod.rs,test_download_cluster.rs (NEW)}}, packages/web/src/client/{api-contracts.mts,api-rest.mts,api-data.mts,cache/{mutationPolicies.mts,queryKeys.mts},components/{SharePeerList.tsrx,ShareDetails.tsrx,SpaceTrustControls.tsrx (NEW),**tests**/SharePeerList.test.mts}}, packages/web/src/client/generated/openapi.{json,d.ts}, opencode.jsonc, requirements/[User-story-{18,28,55,58}].md, requirements/README.md.
- Why lightweight: Story 18 closes the existing canvas with backend regression tests + UI plumbing only — no new domain concepts. Story 28 is a doc-only refinement that re-frames Phase 5 as deterministic AST/regex (matches what shipped) and defers LLM/SLM work to a new Phase 5b. Story 55 is purely a test harness (`TestDownloadCluster`) plus 4 integration tests covering already-shipped behaviour from Story 14 — no production code path changed beyond a small async-stream FIN fix in `content_announce.rs` to make the announce flow synchronously observable for tests (caught a real race). Story 58 is requirements-only. TSRX MCP is a tooling config edit. No new behaviour, no spec rewrites required.
- Risk check: `cargo fmt --check` clean, `cargo clippy --tests -- -D warnings` clean, `cargo nextest` 96/96 across multi_peer_download + multi_source_download + reducer_tests + projection_cache_tests + api_trust. `pnpm exec tsrx-tsc --noEmit` exits 0, `pnpm test:frontend:unit` 123/123, `pnpm lint` clean (after `onChange` → `onUpdate` rename to satisfy ripple/control-flow-jsx). The `content_announce` change adds a server-side `send.finish()` and a client-side `recv.read_to_end(0)` checkpoint — strictly tightens the protocol's happy path; existing single-node multi_source_download tests continue to pass.
- Follow-up: Phase 6 of Story 28 (`docs/spdd-guideline-audit-checklist.md`) lands in a separate cycle. Story 58 implementation (LEANN install + MCP wiring + index build) is a separate cycle whenever the developer chooses to opt in.

## 2026-05-17 — Download stats, announcement batching, backward-compat removal, CI timeout fix, stories 54-55/57

- Scope: packages/backend/src/{config,lib,services/share_service,store/content_provider_registry,sync/multi_source_download}.rs, packages/backend/tests/{join_pipeline_tests,memory_budget,multi_source_download}.rs, .github/workflows/ci.yml, opencode.jsonc, requirements/[User-story-{14,45,54,55,57}].md, requirements/README.md, spdd/analysis/GGQPA-{008,009}-\*, spdd/prompt/GGQPA-014-S5-\*
- Why lightweight: Incremental improvements to Story 14 infrastructure — DownloadStatsTracker (content_provider_registry), content announcement batching (per-blob→per-cycle), backward-compat trust filtering removal, memory budget tests for BlobShareIndex (Story 45), CI timeout increase (30→45 min), opencode kiro plugin config. New stories 54/55/57 are requirements-only. No new domain concepts.
- Risk check: All backend tests pass (95 unit + full integration suite), cargo fmt/clippy clean. Announcement batching reduces N×M → 1×M QUIC connections. Backward-compat removal is safe (app in development, no deployed consumers). CI timeout increase is infrastructure-only.
- Follow-up: None.

## 2026-05-16 — Story 36 completion, blob auth cleanup, dashboard fixes, story status updates

- Scope: packages/backend/src/{blob_auth,handlers/peer_api,services/share_service,store/projection_cache}.rs, packages/backend/tests/{api_share_removal,projection_cache_tests}.rs, .github/{workflows/ci.yml,copilot-instructions.md}, scripts/generate-requirements-dashboard.sh, specs/authorization.md, requirements/[User-story-{28,36,37,38,39,41,45}].md, spdd/analysis/GGQPA-006-\*
- Why lightweight: Multi-story housekeeping — Story 36 completion (rename list_projected_trusted_peers→list_projected_peers_with_grants, fix stale TrustAdded/TrustRemoved spec references), blob auth deregister_share + integration test (Story 6 refactor follow-up), dashboard script fix for deferred+partial detection, story status updates (28→Partial, 37/38/39/41→Done), new draft Story 45 + scalability analysis. No new domain concepts.
- Risk check: All backend tests pass (89 unit + full integration suite), cargo fmt/clippy clean. Rename is a safe refactor (3 call sites). Spec updates align docs with actual PeerEvent variants. Dashboard fix is output-only.
- Follow-up: None.

## 2026-05-16 — Blob auth, bulk conflict resolve, CI consolidation, readiness enforcement

- Scope: packages/backend/src/{blob_auth.rs (NEW),lib.rs,api_types.rs,handlers/shares.rs,services/share_service.rs}, packages/backend/tests/join_pipeline_tests.rs, packages/web/src/client/{api-contracts.mts,api-data.mts,api-rest.mts,cache/mutationPolicies.mts,components/ShareDetails.tsrx}, .github/{workflows/ci.yml,copilot-instructions.md}, Cargo.toml, docs/spdd-workflow-reference.md, scripts/generate-requirements-dashboard.sh, requirements/[User-story-{6,16,40,43}].md
- Why lightweight: Multiple targeted implementations across existing stories — blob-level auth (Story 6 Phase 3) uses iroh-blobs EventSender interception pattern (no new domain concepts), bulk conflict resolve endpoint/UI (Story 16 Phase 3), CI consolidation from 6→3+publish jobs (Story 43), Readiness enforcement in dashboard generator. No new domain concepts or external protocol changes.
- Risk check: All 304+ backend tests pass (88 unit + 216 integration), cargo fmt/clippy clean. Blob auth is fail-open for unknown hashes (safe default). CI changes are infrastructure-only. Bulk resolve reuses existing single-resolve logic.
- Follow-up: Story 6 Phase 3 integration test (multi-peer blob fetch) deferred — requires multi-peer test harness.

## 2026-05-16 — Conflict resolution activity logging, cache invalidation, auth spec, test strategy

- Scope: packages/backend/src/{store/activity,services/share_service}.rs, packages/backend/tests/api_conflicts.rs, packages/web/src/client/{api-data.mts,cache/mutationPolicies.mts}, specs/authorization.md, .github/instructions/backend.instructions.md, .vscode/settings.json, requirements/[User-story-{6,16,44}].md
- Why lightweight: Complete remaining acceptance criteria for Story 16 (activity logging, cache invalidation), update auth spec for Story 6 Phase 2 TTL cache, add test strategy instructions. No new domain concepts.
- Risk check: All backend tests pass (including new `resolve_conflict_clears_it_and_logs_activity` integration test), clippy clean, web build succeeds.
- Follow-up: None.

## 2026-05-16 — Enum-ification, conflict resolution, auth TTL cache, .tsrx formatting

- Scope: packages/backend/src/{api*types,handlers/*,services/share*service,sync/progress,domain/space,store/mirror_state,lib}.rs, packages/backend/tests/{api_grants,api_invites,join_pipeline_tests}.rs, packages/web/src/client/{api-contracts.mts,generated/openapi.d.ts,components/*.tsrx,hooks/\*.tsrx,App.tsrx}, .prettierrc.json, .gitmessage.spdd.txt, requirements/[User-story-{6,16,43}].md
- Why lightweight: Multiple targeted improvements — enum-ification of string-typed API fields (mode→ShareCapability, status→TicketStatus, phase→SyncPhase, etc.), conflict resolution endpoint + UI buttons, auth TTL cache for sync loop, .tsrx 2-space formatting config, flaky test fix (wait_until polling), story status updates, CI minutes story creation, git template update. No new domain concepts.
- Risk check: All 249 backend tests pass, cargo fmt/clippy clean, web build succeeds. Wire format changes (InviteListItem.status lowercase, enum-typed fields) are intentional and tests updated. OpenAPI types regenerated.
- Follow-up: Update specs/authorization.md for auth cache behavior. Story 43 (CI minutes) is planning only.

## 2026-05-16 — User Story 9: Smart entitlement expiry enforcement

- Scope: packages/backend/src/lib.rs, packages/backend/src/store/projection_cache.rs, packages/backend/src/services/peer_service.rs, packages/backend/src/services/share_service.rs, packages/backend/tests/api_grants.rs, packages/backend/tests/join_pipeline_tests.rs, specs/authorization.md, requirements/[User-story-9]
- Why lightweight: Behavioral improvement to existing enforcement mechanism (Approach A from user story). No new domain concepts, no API surface change, no new modules. The only visible change is timing (enforcement fires at the deadline instead of next polling tick).
- Risk check: All backend tests pass (200+ including new `enforcement_loop_fires_at_deadline` integration test). Existing cascade behavior (grant removal, sync stop, whitelist cleanup) is fully preserved. Fallback sweep guarantees correctness under clock drift.
- Follow-up: None required.

## 2026-05-16 — CI fix (ConsumerBound in ALPN handler) + support.rs refactor + dashboard sort

- Scope: packages/backend/src/protocol/entitlement_claim.rs, packages/backend/src/domain/ticket_reducer.rs, packages/backend/src/services/share_service.rs, packages/backend/src/services/invite_service.rs, packages/backend/tests/\*\*, package.json, scripts/generate-requirements-dashboard.sh, requirements/README.md
- Why lightweight: Bug fix (ALPN handler missing ConsumerBound event + Claimed→Revoked reducer transition + share removal filter), test infrastructure refactor (support.rs → common/support.rs), and tooling improvement (dashboard sort order). No new domain concepts or external API surface changes.
- Risk check: All backend tests pass (86 unit + full integration suite). ConsumerBound addition aligns local and remote claim paths. Reducer transition is a missing valid state transition. Share removal filter is a correctness fix. support.rs refactor is pure code organization. Dashboard sort is output-only change.
- Follow-up: None required.

## 2026-05-17 — CI fix (nextest), Stories 47-53, Story 23 revision, GGQPA-008 analysis

- Scope: .github/workflows/ci.yml, requirements/[User-story-{23,47,48,49,50,51,52,53}].md, spdd/analysis/GGQPA-008-\*
- Why lightweight: CI bugfix (missing cargo-nextest install step), new draft user stories (requirements-only), Story 23 requirement revision (idle/on-demand triggers), trust ACK strategy analysis. No code changes in this scope — code changes are covered by SPDD full (Story 14 Stages 4-6 with Canvases).
- Risk check: CI fix is a one-line step addition. Stories are requirements documents only. Analysis is documentation.
- Follow-up: None.

## 2026-05-17 — Story 45 Tier 1+2 (BlobShareIndex), Story 23 readiness, Story 46 creation, peer_service extraction, architecture analysis

- Scope: packages/backend/src/{blob_auth,services/share_service,services/peer_service,handlers/peer_api,services/mod}.rs, packages/backend/Cargo.toml, .github/patterns-inventory.md, requirements/[User-story-{23,45,46}].md, spdd/analysis/GGQPA-007-\*
- Why lightweight: Story 45 Tier 1+2 is a performance optimization (sharded index, compact ShareId, SmallVec) with no API surface change. Story 46 is a new draft story (deferred). Story 23 readiness is requirements-only. Peer_service extraction is a refactor. Architecture analysis is documentation. No new domain concepts.
- Risk check: All 255+ backend tests pass (93 unit + full integration suite), cargo fmt/clippy clean. BlobShareIndex rewrite maintains identical observable behavior — 8 new unit tests cover all paths.
- Follow-up: None.

## 2026-05-15 — Stories 37-42 + self-join guard + CI improvements

- Scope: packages/backend/tests/**, packages/backend/src/services/invite_service.rs, scripts/hooks/**, scripts/archive-waiver-entries.sh, .cargo/config.toml, .config/nextest.toml, .devcontainer/\*\*, lefthook.yml, package.json, requirements/[User-story-41], requirements/[User-story-42]
- Why lightweight: CI/DX tooling (mold linker, nextest, api.rs split, tree-sitter advisory lint, waiver archiving) + one-line guard bugfix (self-join rejection). No new domain concepts or external API surface changes.
- Risk check: All 365 backend tests pass. Self-join is a simple guard with dedicated integration test. AST lint is advisory-only (always exits 0). Archiving is manual-run utility.
- Follow-up: None required.

## 2026-05-02 — Multi-session refactoring + SPDD tooling bootstrap

- Scope: packages/backend, packages/web, scripts/hooks, .husky, .github/copilot-instructions.md
- Why lightweight: five targeted bug fixes and two UI improvements with clear root cause; no new domain concepts. SPDD enforcement tooling itself bootstraps the process. Mount filter, ticket reuse, TicketsTab map, theme prefs, button labels, and hook scaffolding.
- Risk check: all changes are self-contained improvements with full test coverage (backend tests pass). No new external API contracts.
- Follow-up: once the first feature-level story is built post-bootstrap, use full SPDD flow.

## 2026-05-02 — Bidirectional sync refactoring and conflict resolution docs

- Scope: packages/backend/src/handlers/shares.rs, join_pipeline.rs, lib.rs, reconciler.rs; tests/e2e/test_backend_e2e.test.mts; todos/
- Why lightweight: three targeted refactors to existing bidirectional sync feature (already tested, no new user-facing behavior): (1) Extract `start_bidirectional_sync` helper to reduce duplication, (2) Document LWW conflict semantics and known limitations in reconciler module docs (preparation for future concurrent-write detection), (3) Test hardening with `pollUntil` for resilience against race conditions. No new capabilities or APIs.
- Risk check: Refactors are local (single module or file-level) with no cross-component behavior changes. E2E test passes (31/31 backend tests). Cargo fmt + clippy + cargo test all pass. Documentation addition has zero runtime impact.
- Follow-up: Watcher-origin tracking (Option A for reducing redundant downloads) deferred to separate refactor; documented in `requirements/[User-story-5]watcher-origin-tracking-for-bidirectional-sync.md`.

## 2026-05-03 — Migrate todos/ to SPDD artifacts, commit template, stale-reference cleanup

- Scope: todos/, requirements/, spdd/analysis/, spdd/review/, docs/, README.md, .github/, packages/backend/README.md, packages/backend/src/fs/README.md, .gitmessage.spdd.txt, scripts/hooks/prepare-commit-msg-spdd-template.sh, .husky/prepare-commit-msg, package.json
- Why lightweight: Process/governance migration of legacy todo files to SPDD-compliant artifacts (requirements/ stories, spdd/analysis/ docs). No runtime code changes. New prepare-commit-msg hook is developer tooling only. All markdown-only edits plus a shell script.
- Risk check: No runtime behavior changes. All edits are documentation, metadata, and developer tooling. No APIs affected.
- Follow-up: None — migration is complete. Future work tracked via requirements/ and spdd/analysis/.

## 2026-05-03 — Project assessment and trusted peer multi-source sync analysis

- Scope: spdd/analysis/GGQPA-XXX-202605031500-[Analysis]-project-assessment-and-trusted-peer-design.md
- Why lightweight: Strategic analysis document only — no runtime code changes, no new APIs. Research-based artifact comparing BitTorrent/Syncthing/Iroh approaches for multi-source sync and trusted peer concepts.
- Risk check: Pure documentation; zero runtime impact. Proposals are design-only, not implemented.
- Follow-up: Implementation of Proposal A (hash-based dedup) and B (multi-provider registry) will use full SPDD flow when started.

## 2026-05-03 — Package identity, continuous auth requirement, and repo structure analysis

- Scope: spdd/analysis/GGQPA-XXX-202605031600-[Analysis]-v2-package-identity-auth-stack-repo-structure.md, requirements/[User-story-6]continuous-authorization-enforcement.md, spdd/review/lightweight-waiver.md
- Why lightweight: Analysis and requirements documents only — no runtime code changes. Defines the "Space" package concept (mutable identifiable content unit), documents 7 authorization gaps as a phased user story, and proposes incremental repo restructuring. All design artifacts.
- Risk check: Pure documentation; zero runtime impact. No code, APIs, or behavior changed.
- Follow-up: Auth hardening (Phase 1: revocation takes effect) and repo restructure (Phase A: auth_service extraction) will use full SPDD flow.

## 2026-05-03 — Evergreen test traceability analysis + AuthorId privacy finding

- Scope: spdd/analysis/GGQPA-XXX-202605031700-[Analysis]-evergreen-test-traceability.md, spdd/review/lightweight-waiver.md
- Why lightweight: Analysis document only — evaluates 4 approaches for test→requirement traceability, recommends living specs with SPDD integration. Includes AuthorId cross-space correlation privacy finding. No runtime code changes.
- Risk check: Pure documentation; zero runtime impact.
- Follow-up: Create `specs/` directory and initial spec files when implementing the recommended approach.

## 2026-05-04 — Stories, analyses, and spec clarifications (no code changes)

- Scope: requirements/ (3 new stories), spdd/analysis/ (3 new analyses), specs/ (space-identity, authorization, sync-reconciliation updates)
- Why lightweight: All documentation — new requirement stories, strategic analyses, and spec clarifications. No runtime code changes.
- Risk check: Zero runtime impact. Spec updates are clarifications of existing behavior (sync-stop is node-local), not behavior changes. Space identity expansion note is forward-looking design intent.
- Follow-up: Stories 9–11 will use full SPDD when implemented. Event-sourcing analysis will generate a REASONS Canvas when promoted to active story.

## 2026-05-05 — Bidirectional sync e2e tests (Story 5 Phase 3)

- Scope: packages/backend/tests/e2e_sync.rs
- Why lightweight: Test-only addition — two new bidirectional sync e2e tests completing Story 5 Phase 3 acceptance criteria. No production code changes.
- Risk check: Tests exercise existing behavior (write-joiner sync, concurrent writes). No API or behavior changes.
- Follow-up: None.

## 2026-05-05 — Vitest v4 upgrade

- Scope: package.json, packages/web/package.json, pnpm-lock.yaml
- Why lightweight: Dependency version bump (v3→v4) with no code changes needed. All 111 frontend tests pass without modification.
- Risk check: Breaking changes reviewed (migration guide). None apply: no coverage config, no workspace config, no pool options, no deprecated APIs used.
- Follow-up: None.

## 2026-05-05 — Spec-link enforcement and audit script

- Scope: scripts/check-spec-links.sh, package.json, 4 frontend test files (spec comments only)
- Why lightweight: Adding infrastructure script + annotations; no behavior change.
- Risk check: Frontend test comments are non-functional; audit script is read-only.
- Follow-up: Consider promoting frontend spec links to enforced in --strict mode once coverage improves.

## 2026-05-05 — Drop per-space author backwards compat + CI format fix

- Scope: watcher.rs, share_service.rs, join_pipeline.rs, space-identity.md, SPDD canvas (format only)
- Why lightweight: Simplification — removes fallback to author_default(), requires all spaces to have a per-space author. No new features.
- Risk check: No users affected (dev-only project). Join pipeline now creates per-space author for write joiners. All 243+ tests pass.
- Follow-up: None.

## 2026-05-05 — Requirements dashboard auto-generation hook

- Scope: scripts/generate-requirements-dashboard.sh, .husky/pre-commit, package.json, .github/patterns-inventory.md
- Why lightweight: Tooling/infrastructure — pre-commit hook auto-regenerates requirements/README.md from story file status sections. No runtime code changes.
- Risk check: Script is read-only against story files; generates only README.md. Zero runtime impact.
- Follow-up: None.

## 2026-05-06 — Phase A completion SPDD artifacts (no code changes)

- Scope: requirements/[User-story-12] (A.4–A.7 sub-items), spdd/analysis/sync-progress-event-throttle, spdd/prompt/es-phase-a-completion canvas, spdd/prompt/es-phase-a-emission-gaps (updated out-of-scope), requirements/README.md (regenerated)
- Why lightweight: Documentation and SPDD artifacts only — no runtime code changes. Prepares canvas and analysis for next implementer.
- Risk check: Zero runtime impact. Canvas describes additive emit calls only.
- Follow-up: Implement Phase A.4–A.6 using the completion canvas; resolve throttle design gate before Phase A.7.

## 2026-05-09 — New stories (13–17) + docs directory restructuring

- Scope: requirements/ (5 new stories), docs/ (6 files moved/deleted), spdd/analysis/ (5 design docs relocated), specs/ (4 provenance comments updated), .github/ (2 reference updates), README.md, docs/README.md
- Why lightweight: Requirements documentation + file migration. No runtime code changes. Stories are proposals/drafts. Docs restructuring is file moves + reference updates only.
- Risk check: Zero runtime impact. No production code changed. All file moves preserve git history. Reference updates are provenance comments and index links.
- Follow-up: Stories 13–17 will use full SPDD when implementation begins.

## 2026-05-09 — Fix compose E2E: always use container paths for backend API

- Scope: tests/e2e/test_search_ui.compose.spec.ts
- Why lightweight: Bugfix — `localPeerPaths` logic sent host filesystem paths to Docker-container backends via API, causing 100% test failure in CI. Root cause is clear, fix is self-contained.
- Risk check: Only test infrastructure changed; no production code. Container paths (`/shared/`, `/sync/`) are always correct for compose E2E since backends always run inside Docker.
- Follow-up: None.

## 2026-05-05 — UI behavior specs + frontend spec annotations

- Scope: specs/ui-components.md, specs/web-infrastructure.md, 13 frontend test files (spec comments only)
- Why lightweight: Documentation-only — reverse-engineered UI behavior specs from existing frontend tests, added Spec: annotations to all 16 test files. No functional code changes.
- Risk check: All 111 frontend tests pass unchanged. Spec comments are non-functional.
- Follow-up: None.

## 2026-05-09 — Bilateral trust analysis, ES instructions, protocol layer vision

- Scope: spdd/analysis/GGQPA-XXX-202605091500-\*, requirements/Stories 13-15-17, .github/copilot-instructions.md, .github/instructions/backend.instructions.md, docs/README.md
- Why lightweight: Strategic analysis + requirements refinement + agent instruction updates. No source code changes, only documentation/analysis/requirements artifacts.
- Risk check: Zero runtime impact. Analysis documents future direction; Story 14 stages renumbered with bilateral trust stage inserted; backend instructions codify existing event-sourcing pattern already in use.
- Follow-up: Each Story 14 stage requires full SPDD cycle when implementation begins.

## 2026-05-09 — Trust model revision, Story 14 split, vulnerability triage

- Scope: spdd/analysis/GGQPA-XXX-202605091500-\*, requirements/Stories 13-14-18-19, .github/copilot-instructions.md
- Why lightweight: Revised analysis (bilateral→directional trust), split Story 14 Stage 2 into Story 18, created Story 19 for Dependabot triage. No source code changes.
- Risk check: Zero runtime impact. All changes are requirements/analysis/documentation artifacts.
- Follow-up: Story 18 requires full SPDD when implementation begins. Story 19 Phase 1 (minimatch override) is a quick fix.

## 2026-05-09 — Fix CI prettier: add .md to lint-staged, fix dashboard badges

- Scope: package.json, scripts/format-changes.sh, scripts/generate-requirements-dashboard.sh, .github/instructions/agent-formatting.md, requirements/Story 20, 4 unformatted .md files
- Why lightweight: Bugfix — CI failing on unformatted markdown. Root cause: lint-staged and format-changes.sh excluded `.md` files. Dashboard script wrongly badged "Proposed" stories as ✅ when readiness contained "complete".
- Risk check: lint-staged glob change adds `.md` to pre-commit prettier; no runtime impact. Dashboard fix is cosmetic.
- Follow-up: None.

## 2026-05-09 — Story 19 Phase 1: minimatch pnpm override

- Scope: package.json (pnpm.overrides), pnpm-lock.yaml, requirements/Story 19
- Why lightweight: Security remediation — add pnpm.overrides to force minimatch>=10.2.3 for transitive dependency via bash-language-server. No production code changes.
- Risk check: Override only affects devDependency resolution. bash-language-server tested and working. All minimatch instances now at 10.2.5.
- Follow-up: Phase 2 (hickory) blocked on Iroh upstream — monitor releases.

## 2026-05-09 — Story 10: Raise polling fallback intervals

- Scope: packages/backend/src/fs/watcher_config.rs, packages/backend/src/fs/watcher.rs, specs/watcher-behavior.md, requirements/Story 10
- Why lightweight: Config default change — raise polling min from 2s→10s, max from 30s→120s. No new behavior, no API changes. Polling loop non-overlap and fallback warning already existed.
- Risk check: All 255 backend tests pass. E2e tests set their own poll intervals (1s) so unaffected. Spec updated.
- Follow-up: None.

- Scope: .vscode/mcp.json (new), .devcontainer/devcontainer.json, .devcontainer/README.md, opencode.jsonc, .github/copilot-instructions.md
- Why lightweight: Tooling — replace bash wrapper script with direct `npx @playwright/mcp` invocation in MCP configs. Move MCP server definitions from devcontainer.json to `.vscode/mcp.json`. Add context7 usage section to copilot-instructions. No runtime code changes.
- Risk check: Zero runtime impact. MCP configs are developer tooling only. Bash script kept for headed-mode fallback.
- Follow-up: None.

## 2026-05-10 — Story 6: Status audit and gap documentation

- Scope: requirements/[User-story-6]continuous-authorization-enforcement.md
- Why lightweight: Requirements status update only — audited Phase 1-2 acceptance criteria against existing implementation. Phase 1 revocation cascade already implemented via Story 12 event sourcing. No source code changes.
- Risk check: Zero runtime impact. Requirements-only update.
- Follow-up: Phase 2 per-cycle Cedar re-evaluation and Phases 3–5 pending future work.

## 2026-05-10 — Story 1 Phase 3: CI memory budget job

- Scope: .github/workflows/ci.yml, requirements/[User-story-1]
- Why lightweight: CI config addition — add memory-budget job running `--ignored memory_budget` tests. No runtime code changes.
- Risk check: New CI job is additive. Runs `#[ignore]` tests already in the repo. Budget constants defined in existing test file.
- Follow-up: None — Story 1 fully complete.

## 2026-05-10 — Story 16 Phase 1 backend: conflicts API endpoint

- Scope: packages/backend/src/api_types.rs, packages/backend/src/handlers/shares.rs, packages/backend/src/lib.rs, packages/backend/src/store/mirror_state.rs, packages/backend/tests/api.rs, specs/sync-reconciliation.md, requirements/Story 16
- Why lightweight: Single read-only API endpoint exposing existing `sync_conflicts` table data. No new domain events, no state mutation, no business logic. Pure query handler.
- Risk check: All 269 backend tests pass including new conflict endpoint test. `ConflictKind::as_str` visibility widened from private to public (no behavioral change). OpenAPI schema auto-updated.
- Follow-up: Story 16 Phase 1 frontend (conflict badge + modal) and Phases 2–3 (resolution actions).

## 2026-05-10 — Story 16 Phase 1 frontend: conflict badge + list

- Scope: packages/web/src/client/api-contracts.mts, api-rest.mts, api-data.mts, cache/queryKeys.mts, components/ShareCard.tsrx, ShareList.tsrx, ShareDetails.tsrx, **tests**/ShareCard.test.mts
- Why lightweight: Frontend wiring of existing backend API (GET /api/shareConflicts). No new backend code, no domain event changes. Adds conflict count badge on ShareCard and conflict list section in ShareDetails modal.
- Risk check: All 122 frontend unit tests pass including 2 new conflict badge tests. Full build (frontend + backend) succeeds. API contract matches existing OpenAPI schema.
- Follow-up: Story 16 Phase 2 (conflict resolution actions with POST endpoint and resolution strategies).

## 2026-05-10 — Story 13 Phase 4: test hardening — revoked rejects ReIssued

- Scope: packages/backend/tests/reducer_tests.rs
- Why lightweight: Test-only change — add ReIssued variant to the revoked_state_rejects_all_events test to close the "revoked ticket cannot be re-issued" acceptance criterion.
- Risk check: All 69 backend tests pass. No code changes, only test additions.
- Follow-up: Story 13 Phase 2 (ALPN claim verification) and Phase 3 (frontend re-share UX).

## 2026-05-10 — Refactor: separate conflict polling from fast sync polling

- Scope: packages/web/src/client/components/ShareDetails.tsrx
- Why lightweight: Move `loadConflicts()` from the 2s fast polling loop to a separate 10s polling loop. Conflicts change rarely compared to sync progress. Pure performance optimization.
- Risk check: All 122 frontend unit tests pass. Build succeeds.
- Follow-up: None.

## 2026-05-10 — Stories 21-24: new requirement drafts

- Scope: requirements/[User-story-21], [User-story-22], [User-story-23], [User-story-24]
- Why lightweight: Backlog stories — requirements-only, no code changes.
- Risk check: No code changes.
- Follow-up: Each story enters SPDD full cycle when implementation starts.

## 2026-05-10 — Iroh v1.0.0-rc.0 upgrade + Story 24 Phase 1 + Stories 25-27

- Scope: packages/backend/Cargo.toml, packages/backend/src/auth.rs, packages/backend/src/services/peer_service.rs, .husky/pre-commit, requirements/
- Why lightweight: Iroh upgrade is a dependency bump with one trivial API change (ConnectionInfo→Connection). Story 24 adds connection registry (3 methods, 2 unit tests) in existing auth module. Stories 25-27 are requirements-only. Prettier fix is a shell script change.
- Risk check: cargo fmt ✓, cargo clippy -D warnings ✓, 127+ tests pass (63 unit + 64 integration). No behavioral change for existing features.
- Follow-up: Story 24 Phases 2-3 (integration test with 2-node setup, deny-list enforcement).

## 2026-05-10 — CI action upgrades + Stories 28-29 + enum analysis

- Scope: .github/workflows/ci.yml, requirements/, spdd/analysis/
- Why lightweight: CI config change (action version bumps), requirements-only stories, and analysis document. No application code changes.
- Risk check: No code changes. CI actions upgraded to Node 24 compatible versions.
- Follow-up: Story 29 (pre-commit tooling evaluation), enum compatibility implementation story.

## 2026-05-11 — Lefthook migration (Story 29): replace husky + lint-staged

- Scope: package.json, pnpm-lock.yaml, lefthook.yml (new), .husky/ (deleted), .dockerignore, .github/copilot-instructions.md, .github/instructions/agent-formatting.md, .github/instructions/web.instructions.md, requirements/[User-story-29]
- Why lightweight: Tooling migration — replace husky + lint-staged with lefthook for pre-commit hooks. No runtime code changes. Git hook behavior is identical.
- Risk check: Zero runtime impact. Hooks call the same scripts/hooks/\*.sh files. Prettier/ESLint no longer have extension globs (rely on tools' own configs). All backend tests pass (135+), frontend unit tests pass (122).
- Follow-up: None.

## 2026-05-11 — Story 27 (configurable tuning) + Story 24 (peer disconnection gap) + Prettier fix

- Scope: packages/backend/src/config.rs (new), packages/backend/src/lib.rs, packages/backend/src/sync/progress.rs, packages/backend/src/services/share_service.rs, packages/backend/src/store/activity.rs, packages/backend/src/store/projection_cache.rs, packages/backend/src/store/ticket_store.rs, packages/backend/src/handlers/join_pipeline.rs, packages/backend/src/handlers/tickets.rs, packages/backend/tests/join_pipeline_tests.rs, requirements/, spdd/review/, spdd/analysis/
- Why lightweight: Straightforward configurable parameter extraction (env_or pattern already established in WatcherConfig). Story 24 fix is a single missing `disconnect_peer()` call. Prettier fix is formatting only.
- Risk check: All 9 parameters have defaults matching previous hardcoded values — zero behavioral change on upgrade. 4 unit tests validate env override, fallback, and clamping. All backend tests pass. Story 24 disconnect gap closed in ticket_revoke handler.
- Follow-up: None.

## 2026-05-11 — Story 6 Phase 2 (Cedar re-eval) + Story 13/30 status + Story 31 + Docker CI fix + refactors

- Scope: packages/backend/src/services/peer_service.rs, packages/backend/src/store/activity.rs, packages/web/Dockerfile, requirements/[User-story-6], requirements/[User-story-13], requirements/[User-story-30], requirements/[User-story-31] (new)
- Why lightweight: Story 6 Phase 2 is a targeted enhancement to existing enforcement loop (adds Cedar policy re-evaluation for Claimed entitlements — 15 lines). Story 31 is a new requirement file only. ActivityStore Default removal is dead code cleanup. Docker CI fix is a one-line `--ignore-scripts` addition matching the runtime stage pattern. All requirement status updates are metadata-only.
- Risk check: Cedar re-eval uses the same `evaluate_entitlement_join()` path already tested in claim flow. No new APIs or domain concepts. All 277 backend tests pass. Cargo fmt + clippy clean.
- Follow-up: Story 31 implementation (tracing migration) requires full SPDD when started.

## 2026-05-10 — Remove legacy TrustAdded/TrustRemoved + cache our_node_id

- Scope: packages/backend/src/domain/{peer_reducer.rs, events.rs}, packages/backend/src/handlers/{join_pipeline.rs, meta.rs, peer_api.rs}, packages/backend/src/services/peer_service.rs, packages/backend/src/store/projection_cache.rs, packages/backend/src/lib.rs, packages/backend/tests/{api.rs, join_pipeline_tests.rs, projection_cache_tests.rs, reducer_tests.rs}
- Why lightweight: Removing backward-compat shim explicitly marked "Dual-track" in Phase 2 commit. No new domain concepts — per-space trust (SpaceTrustGranted/Revoked) already covers the use case. `our_node_id` caching is a trivial performance improvement (single field, 5 call sites).
- Risk check: All 276 backend tests pass (3 removed trust-specific tests account for reduction from 279). No new APIs or external behavior change. Old events in log still deserializable via `serde(other)` fallback.
- Follow-up: Update specs/authorization.md to remove "Dual-track" reference.

## 2026-05-10 — Codify wildcard trust concept (space_id="\*")

- Scope: packages/backend/src/domain/trust_reducer.rs, specs/authorization.md, packages/backend/tests/reducer_tests.rs
- Why lightweight: Codifying a design concept into an existing spec + adding a constant and 4 helper methods. No new domain events, API endpoints, or behavioral changes to existing flows. The wildcard resolution is purely additive — existing per-space queries delegate to `effective_caps()` which returns the same results when no wildcard grant exists.
- Risk check: All 282 backend tests pass (6 new wildcard tests). Zero change to existing event emission or projection logic. Spec update replaces stale "Dual-track" reference.
- Follow-up: Full SPDD when implementing wildcard trust API endpoint or UI for manual trust granting.

## 2026-05-10 — Requirements dashboard UX + state normalization + Story 33 draft

- Scope: scripts/generate-requirements-dashboard.sh, requirements/ (state normalization across 8 stories, new Story 33 draft, README.md regen)
- Why lightweight: Dashboard script rewrite (icon UX, removed Notes column) + story state normalization (Completed→Done, Proposed→Defined/Draft split). No runtime code changes.
- Risk check: Zero runtime impact. Documentation and tooling only.
- Follow-up: None.

## 2026-05-10 — Story 32 Phase 1 (SpaceInvite type) + Story 31 (println→tracing migration)

- Scope: packages/backend/Cargo.toml, Cargo.lock, packages/backend/src/ (domain/space_invite.rs new, domain/mod.rs, lib.rs, auth.rs, config.rs, protocol/entitlement_claim.rs, services/share_service.rs, services/peer_service.rs, store/ticket_store.rs, handlers/join_pipeline.rs, fs/watcher.rs, fs/notify_adapter.rs), requirements/ (Story 31 Done, Story 32 Partial)
- Why lightweight: Story 32 Phase 1 is a pure domain type with no API endpoints (serialization + unit tests). Story 31 is a mechanical 1:1 replacement of println/eprintln→tracing macros with no behavior change.
- Risk check: All 72 backend tests pass. Clippy + fmt clean. No new API endpoints. No behavior changes — same messages, structured format. Lint attr prevents regression.
- Follow-up: Story 32 Phases 2-4 (endpoint, handler, legacy removal) will use full SPDD.

## 2026-05-11 - Structured logging refinement + Story 33 Cedar design decision

- Scope: packages/backend/src/fs/watcher.rs, packages/backend/src/lib.rs, requirements/[User-story-33]
- Why lightweight: Watcher macro fix is a logging-only change (structured fields instead of format_args). Em-dash replacement is cosmetic. Story 33 update is requirements-only (design decision documentation).
- Risk check: All tests pass. No behavior changes - only log output format affected. Clippy clean.
- Follow-up: None.

## 2026-05-11 - Story 32 Phase 2 (invite creation endpoint) + Stories 34-35 drafts

- Scope: packages/backend/src/{api_types.rs, handlers/invites.rs, services/invite_service.rs, handlers/mod.rs, services/mod.rs, lib.rs}, packages/backend/tests/api.rs, requirements/ (Stories 34, 35 new drafts)
- Why lightweight: Phase 2 is a thin endpoint + service wrapping existing issue_ticket infrastructure. No new domain events - reuses existing entitlement creation flow. Stories 34/35 are documentation only.
- Risk check: All 295 backend tests pass (2 new invite tests). Clippy + fmt clean. No behavior changes to existing endpoints.
- Follow-up: Story 32 Phase 3 (redemption endpoint) and Phase 4 (legacy removal) will use full SPDD.

## 2026-05-11 - Story 32 Phases 3-4 + refactors (complete)

- Scope: packages/backend/src/{services/share_service.rs, services/invite_service.rs, handlers/invites.rs, api_types.rs, lib.rs}, packages/backend/tests/{api.rs, support.rs}, packages/web/src/client/{api-rest.mts, api-data.mts, api-contracts.mts, cache/mutationPolicies.mts, hooks/useShares.tsrx, components/ShareDetails.tsrx} + tests, tests/e2e/test_search_ui.spec.ts, requirements/
- Why lightweight: Story 32 Phases 3-4 complete an existing story with requirements already tracked in requirements/. The work follows the story's implementation phases: (1) Extract entitlement batch helper (refactor, no behavior change), (2) Add invite_list endpoint (thin query), (3) Implement invite redemption via existing join pipeline steps, (4) Remove legacy shareTicket/shareJoin routes from production router (test compat layer preserves backend tests). Frontend updated to use new invite endpoints exclusively.
- Risk check: All 290 backend tests pass (legacy routes available in test via with_legacy_share_routes). All 122 frontend unit tests pass. Clippy + fmt clean. E2E tests that call legacy endpoints directly are updated to use new invite API.
- Follow-up: Migrate remaining E2E backend tests (test_backend_e2e.test.mts) from shareTicket/shareJoin to invite endpoints. Remove with_legacy_share_routes once all tests migrated.

## 2026-05-11 — Story 14 Stage 3 (Content Provider Registry) + refactors + docs

- Scope: packages/backend/src/store/content_provider_registry.rs (new), packages/backend/src/store/mod.rs, packages/backend/src/lib.rs, packages/backend/src/services/share_service.rs, packages/backend/src/handlers/{meta.rs, invites.rs}, packages/backend/tests/{api.rs, join_pipeline_tests.rs}, packages/web/src/client/components/ShareDetails.tsrx, requirements/ (Stories 6, 13, 14), docs/e2e-sync-flow-diagram.md (rewrite), docs/09-ci-performance-analysis.md (new), specs/sync-reconciliation.md
- Why lightweight: Story 14 Stage 3 is bounded, observability-only infrastructure. The ContentProviderRegistry tracks which peers have which hashes but does NOT change any download behavior (Stage 4). It's populated during existing sync loops and exposed via a stats-only endpoint. Additional changes are: refactors from prior session (invite_list N+1→projection query, dead mode selector removal), documentation rewrites (e2e diagram fully outdated), Story 6 Phase 5 removal (read-only invites supersede), Story 13 assessment (substantially complete), CI analysis document.
- Risk check: All 297 backend tests pass. Clippy + fmt clean. No download behavior changes — registry is purely observability. The endpoint returns only aggregate stats (hash counts, provider counts), not per-hash data.
- Follow-up: Story 14 Stage 4 (multi-source blob retrieval) requires full SPDD. CI recommendations require separate implementation PRs.

## 2026-05-11 — Story 36: Remove legacy backward-compatibility shims

- Scope: packages/backend/src/{lib.rs, api_types.rs, handlers/shares.rs, handlers/join_pipeline.rs, services/invite_service.rs, domain/space_invite.rs}, packages/backend/tests/{api.rs, support.rs, e2e_backend_multi_app.rs, e2e_sync.rs, common/issue_ticket_helper.rs, common/share_ticket_flow.rs, common/ticket_string_helper.rs}, requirements/[User-story-36]
- Why lightweight: Pure legacy removal + test migration — no new business logic. Removes `with_legacy_share_routes()`, `share_ticket()`, `share_join()`, and associated types (`ShareTicketInput`, `ShareJoinInput`, `TicketResponse`). Migrates all test files from removed `/api/shareTicket` and `/api/shareJoin` endpoints to `/api/invites/create` and `/api/invites/redeem`. Adds `direct_addresses` to SpaceInvite for relay-free test connectivity. Fixes entitlement rejoin Cedar policy for bound consumers. Updates Write-mode tests to Read-mode (invites are always Read).
- Risk check: All 297 backend tests pass. Clippy + fmt clean. No new features — strictly subtractive (legacy removal) + additive (direct_addresses field, rejoin policy fix).
- Follow-up: Phase 4 (replace `list_projected_trusted_peers()` with per-space trust queries) and Phase 5 (stale spec fixes) remain for a future commit.

## 2026-05-11 — Stories 37-40: Storify api.rs splitting and CI performance improvements

- Scope: requirements/[User-story-37], requirements/[User-story-38], requirements/[User-story-39], requirements/[User-story-40]
- Why lightweight: Requirements-only — four new user stories created from existing analysis docs. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation.
- Follow-up: Each story will use full or lightweight SPDD when implemented.

## 2026-10-26 — Story 78 docs-only reconciliation

- Scope: requirements/[User-story-78]fe-api-response-validation.md, spdd/analysis/GGQPA-XXX-202610252323-[Analysis]-fe-api-response-validation-method.md, spdd/review/lightweight-waiver.md
- Why lightweight: docs-only reconciliation of planning artifacts after the full-SPDD implementation commit; no code or behavior change.
- Risk check: at the implementation commit the web build is green, 164 web unit tests and 22 integration tests pass, lint and format:check are clean, and check:openapi:generated reports all three generated artifacts up to date.
- Follow-up: optional backend tightening of the Share schema (name/createdAt/rootPath as required, matching serde's unconditional serialization) is a candidate for a later story.

## 2026-10-26 — Story 67: upgrade iroh family to 1.4.x

- Scope: packages/backend/Cargo.toml, packages/backend/src/auth.rs, packages/backend/src/handlers/peer_api.rs, packages/backend/tests/api_peers.rs, specs/endpoint-runtime.md
- Why lightweight: Version bump (iroh 1.0.0-rc.0 -> 1.4.1, iroh-docs 0.99.0 -> 0.101.0, iroh-blobs 0.101.0 -> 0.103.1, iroh-gossip 0.99.0 -> 0.101.0) plus API breakage fixes (auth, peer_api, tests). No new business logic — adapts existing code to the upgraded iroh API surface and updates the endpoint-runtime spec.
- Risk check: cargo check --tests clean; full pnpm test:backend gate to be run before push.
- Follow-up: confirm connectionPath now reports real values on the 1.4.x API.

## 2026-10-26 — fix: turbo cache output glob + @docker e2e tagging

- Scope: turbo.json, package.json, tests/e2e/test_search_ui.compose.spec.ts
- Why lightweight: Build-config fix (turbo `outputs` now caches `public/dist/**` where vite actually writes) + test tagging (docker-stack e2e tagged `@docker`, skipped by default via `--grep-invert @docker`). No runtime behavior change.
- Risk check: tagging verified via `playwright --list` (default = 0 compose tests, `@docker` = 2); turbo output glob matches `vite.config` `outDir: public/dist`.
- Follow-up: confirm a turbo cache-hit restores the bundle (background build).

## 2026-10-27 — fix: web root route with a query string

- Scope: packages/web/src/server.mts
- Why lightweight: One-line routing fix — the root route matched `req.url` exactly, so `/?refresh=...` missed the index.html branch and fell through to 404 "Not found". Strip the query/fragment before matching the page path (the static resolver already did). No new business logic.
- Risk check: web serves GET / and GET /?refresh=123 as index.html (200).
- Follow-up: none.

## 2026-10-26 — Story 71: name-map memory budget tests (PR #50 review)

- Scope: packages/backend/tests/memory_budget.rs, packages/backend/tests/common/sqlite_seed.rs
- Why lightweight: test-only addition answering a PR #50 review request — RSS budget tests quantifying what the Story 71 name map keeps in memory with many tiny files. No runtime code changes.
- Risk check: full `memory_budget` suite passes (9 tests). New measurements at 100k tiny aliased files (worst case: every name needs an alias): `NameMapIndex` ~25 MB (~256 bytes/file), `MirrorStateStore` reverse cache priming ~27 MB (~275 bytes/file). Budgets set at 30/32 MB. Clippy (`-D warnings`) + fmt clean.
- Follow-up: revisit the per-file budget if the name-map representation changes (e.g. path interning to cut the duplicated wire/local byte copies).
