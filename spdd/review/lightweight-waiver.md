# Lightweight SPDD Waiver

Use this file only for commits that intentionally skip full SPDD.
Update the entry for each commit where you rely on lightweight flow.
Archive old entries with `bash scripts/spdd-archive.sh waivers`.
Entry template: `spdd/template/lightweight-waiver-entry.md`.

---

## 2026-10-31 — fix(web): turn off a claimed link from the tickets tab (Story 111)

- Scope: packages/web/src/client/components/TicketsTab.tsrx (revoke gate: enabled for `pending` and `claimed`, disabled for `expired` and `revoked`), packages/web/src/client/components/**tests**/TicketsTab.test.mts (per-status revoke-button regression test), specs/ui-components.md (§ Tickets Tab — button availability restated with the states revocation is valid from), requirements/[User-story-111]ticket-revoke-ui-claimed.md (new card, State Implemented, criteria ticked), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Root-cause bugfix closing the UI half of Story 89 — the backend `/api/tickets/revoke` gate and its cascade already accept `Pending | Claimed`; the change is one status predicate plus its test, with no new API surface, schema, policy or i18n string.
- Risk check: TDD — the per-status test failed before the change (`claimed` rendered `disabled: true`) and passes after; the pre-existing pending-enabled and revoked-disabled expectations stay green; eslint, prettier, web unit and integration suites run locally.
- Follow-up: none — the web UI now matches the documented revocation contract in both states.
## 2026-10-31 — docs(requirements): file Stories 112-114 from the Story 70 findings

- Scope: requirements/[User-story-112]provider-attribution-on-the-share-path.md, requirements/[User-story-113]one-invite-admits-many-peers.md, requirements/[User-story-114]revocation-cascades-to-reshared-access.md, requirements/[User-story-70]three-peer-scenario-tests.md (Findings now name the card that tracks each item), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Requirements-only cards answering the owner's PR #122 review question about follow-up stories. Each records a measured finding from the three-peer scenarios and the decision it needs; no code, API, schema or policy change, and `specs/` is untouched.
- Risk check: Zero runtime impact. The two new statement-level decisions are marked as needing an owner pick (provider attribution direction, invite claim bound), so no implementation can start off an unapproved card; Stories 54, 57, 79 and 13 are cross-referenced so the overlapping scope stays visible.
- Follow-up: none.

## 2026-10-31 — test(backend): three-peer scenarios cite spec lines, not stories (PR #122 review)

- Scope: packages/backend/tests/common/three_peer.rs, packages/backend/tests/three_peer_{churn,swarm,transitivity}.rs, spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Doc-comment and literal cleanup answering the owner's PR #122 review note "Don't refer to stories in the code". Drops the Story 70 / AC markers from the four test files and anchors each scenario to the statement it pins (AUTH-015–018 in `specs/authorization.md`, SYNC-002/004/005 in `specs/sync-reconciliation.md`), already added by this PR. Workspace-name literals `story70-*` become `three-peer-*`. No assertion, product code, API, schema or policy change.
- Risk check: `cargo fmt --all --check` clean; the only non-comment edits are the four workspace name literals passed to `create_share`, which no test asserts on.
- Follow-up: none.

## 2026-10-31 — docs(specs): ticket state machine diagram (PR #118 review)

- Scope: specs/ticket-lifecycle.md (§ Ticket State Machine: Mermaid `stateDiagram-v2` of the reducer's transitions), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Docs-only addition answering the owner's PR #118 review note that Story 13's card asks for the re-issue state diagram in this file. The graph restates `ticket_reducer.rs`'s `reduce` match arms already tabulated in the matrix below it — no code, API, schema or policy change.
- Risk check: Zero runtime impact. No new `specs/... § "..."` references, so `check-spec-links` / `check-spec-ids` coverage is unchanged; the block is documentation-only.
- Follow-up: none.

## 2026-10-31 — test(e2e): ui-smoke finding-10 layout assertion measures the settled layout (Story 110)

- Scope: packages/web/e2e/ui-smoke.spec.mts (finding-10 mobile test: atomic two-rect sample, settle poll, DOM-order checks), requirements/[User-story-110]ui-smoke-finding-10-layout-settle-race.md, requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Test-only determinism fix with a measured root cause — the assertion compared bounding boxes from two reads that could straddle a render of the still-settling shares list; no product code, API, schema or policy change.
- Risk check: RED measured on the deployed edge before the fix (`Expected: >= 369 / Received: 349`, the filed live signature); the fixed test green 3 consecutive runs per host on the two-host edge with real state; local ui-smoke suite green unthrottled and with `UI_BUNDLE_DELAY_MS=3000` (45 passed each); prettier/eslint, web unit 229/229, web integration 28/28 and `pnpm test:e2e:quick` (14 passed) green.
- Follow-up: none — closes user story 110 when the PR merges.

## 2026-10-31 — test(e2e): ui-smoke waits for app readiness before clicking navigation (Story 104)

- Scope: packages/web/e2e/ui-smoke.spec.mts (app-ready waits before navigation, bounded drawer retries, slow-edge repro knobs), requirements/[User-story-104]ui-smoke-waits-for-boot-before-nav.md (State -> Implemented, AC evidence), requirements/[User-story-103]owner-restart-stalls-live-sync-on-live-hosts.md (prettier drift only), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Test-only bugfix with a measured root cause closing the acceptance criteria of user story 104 — no product code, API, schema or policy change.
- Risk check: RED measured before the fix (3 of 3 navigating mobile tests timing out on the nav click under the slow-edge knobs, matching the live signature); the whole suite green after in three modes (3 s bundle delay, bundle + probe throttle, unthrottled — 45 passed each); boot-state tests untouched and green; prettier/eslint, web unit 229/229, web integration 28/28 and `pnpm test:e2e:quick` (14 passed) green.
- Follow-up: live-edge verification — `ui-smoke` 3 times per host after the next deploy — then Story 104 closes to Done.

## 2026-10-31 — docs(specs): API route contracts and statement IDs for unbound rules (Story 108)

- Scope: specs/api-surface.md (§ Route Coverage — every OpenAPI route named in a spec contract or listed as OpenAPI-only), specs/authorization.md (§ Trust API Contract TRUST-001..004, § Self-Join Rejection JOIN-001), specs/sync-reconciliation.md (§ Bulk Conflict Resolution CONF-001, § Multi-Source Download FETCH-001..003), specs/operator-auth.md (OPAUTH-001..007), specs/watcher-behavior.md (WATCH-004..007), specs/endpoint-runtime.md (IROH-001..004), specs/space-identity.md (shareCreate/shareRemove/validatePath named in their governing sections), Spec: bindings in packages/backend/tests/{api_trust,api_conflicts,api_invites,multi_source_download,api_admin_auth,iroh_bind_port,node_identity,api_shares,api_share_removal,notify_latency,api_authorization,join_pipeline_tests}.rs and comment-only Spec: lines in packages/backend/src/{admin_token,lib,fs/watcher_config}.rs, one new endpoint test plus one extended assertion in api_admin_auth.rs, requirements/[User-story-108]contracts-for-unspecced-api-and-unbound-specs.md (State Defined -> Implemented, criteria ticked), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Living-spec documentation of current behavior and test-to-spec bindings; one new test and one extended assertion bind existing contracts; no behavior change.
- Risk check: `pnpm check:spec-ids` green (91/91 IDs cited, 0 findings) and `pnpm check:spec-links` green on the change; the touched test targets run locally (see the PR for the recorded results).
- Follow-up: the UNBOUND markers this story leaves in place (token rotation path, re-join exemption, remote self-join path, bind-port startup failure, poll-fallback readiness, resolve-all empty case) are the next conformance-audit findings.

## 2026-10-31 — docs(specs): Story 107 ticket lifecycle matrix + spec-link integrity

- Scope: specs/ticket-lifecycle.md (§ Ticket State Machine matrix with restart column, § Cross-Version Enum Compatibility, TLC-003 in § Ticket Constraint System), specs/sync-reconciliation.md (§ Sync Lifecycle matrix), specs/authorization.md (§ Self-Join Rejection), specs/ui-components.md (§ Share and Join Forms / Mount Quick Select; unwrapped the § "Probe-First Auth Gate" reference), specs/web-infrastructure.md (TB-WEB-PATH heading matched to its references), scripts/check-spec-links.sh (§ reference resolution + --self-test fixture), packages/backend/src/domain/ticket_policy.rs (unknown-constraint rejection test), Spec: line retargets in packages/backend/tests/{reducer_tests,e2e_sync,e2e_backend_multi_app,multi_source_download,api_authorization,join_pipeline_tests}.rs and the web test files + packages/web/e2e/ui-smoke.spec.mts, requirements/[User-story-107]ticket-lifecycle-matrix-and-spec-link-integrity.md (State Defined -> Implemented, criteria ticked), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Living-spec documentation of current behavior, spec-traceability tooling and one unit test binding an existing contract; no behavior change.
- Risk check: `pnpm check:spec-links` green (living surface fully resolved; 68/68 spec IDs cited) and its new self-test proves unresolvable § headings fail the gate; the unit test passes; fmt/clippy/nextest run locally (see the PR for the recorded results).
- Follow-up: file the matrix cells marked `UNBOUND` as conformance-audit findings; Story 108 builds its contract sections on the new checker.

## 2026-10-31 — docs(stories): Story 13/87 live gate — expired-ticket re-share is claimable

- Scope: requirements/[User-story-13]ticket-re-sharing-with-entitlement-isolation.md (AC2 ticked, State Blocked -> Done), requirements/[User-story-87]reissued-entitlement-expiry-projection.md (State Implemented -> Done with the live evidence), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Docs-only reconciliation of measured live evidence on the two-host deployment; no code, spec or script change.
- Risk check: Zero runtime impact. Measured on the deployed build (master `9303380`, hot-patched 2026-10-31 01:07 on both hosts — one identical backend binary, sha256 `45603ea8…`, whose symbol table carries the `TicketWindow` type introduced by PR #107): 20/20 live probe checks passed, including the 403 `ticket unavailable` negative control on the original expired invite. No infrastructure identifiers in the cards (host-a/host-b only).
- Follow-up: none — Story 87 and Story 13 close out the expired-ticket re-share defect.

## 2026-10-31 — docs(stories): Story 103/105 live-gate evidence, Stories 85/103/105 -> Done

- Scope: requirements/[User-story-103]owner-restart-stalls-live-sync-on-live-hosts.md (live-gate evidence, AC 1 ticked, State -> Done), requirements/[User-story-85]restart-stops-live-sync.md (live owner-restart row verified, State -> Done), requirements/[User-story-105]ticket-constraint-update-replaces-whole-set.md (live repro evidence, State -> Done), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Docs-only reconciliation of measured live evidence on the two-host deployment; no code, spec or script change.
- Risk check: Zero runtime impact. Evidence measured on the deployed build (master `9303380`, hot-patched): Story 103 gate 3/3 owner-restart cycles with adds within 30 s, down-window file and post-restart tombstone applied, joiner never restarted; Story 105 repro passed (constraint set replaced exactly, claim after the added 60 s limit denied, HTTP 403). No infrastructure identifiers in the cards (host-a/host-b only).
- Follow-up: none — Story 85, Story 103 and Story 105 are the closing cards for the Night 1 live-gate findings.

## 2026-10-31 — fix(tickets): revoke a fully-claimed ticket (Story 89)

- Scope: packages/backend/src/handlers/tickets.rs (revocation gate covers `Pending | Claimed`), packages/backend/tests/api_tickets.rs (claimed-revoke regression test; the 409 test now revokes through the API), specs/ticket-lifecycle.md (§ Ticket Revocation), requirements/[User-story-89]ticket-revoke-claimed-noop.md (State Defined -> Implemented, criteria ticked), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Root-cause bugfix closing user story 89 acceptance criteria — the handler gate excluded the claimed state and the cascade itself is unchanged; no new API surface, schema or policy.
- Risk check: TDD — the claimed-revoke test failed before the fix with the live signature (`claimed` returned instead of `revoked`) and passes after; the pending revoke path, the 409 re-share path, Story 87's re-issue window, Story 101's rejection and Story 105's constraint semantics stay green; full backend gate run locally.
- Follow-up: re-run the live repro on a deployed host with the next release, then close the card to Done.

## 2026-10-31 — fix(backend): removed Spaces stay removed across a restart (Story 106)

- Scope: packages/backend/src/store/projection_cache.rs (removed_share_ids removal projection), packages/backend/src/services/share_service.rs (resume_local_doc_syncs, rebuild_blob_share_index and list_spaces skip removed Spaces), packages/backend/src/handlers/join_pipeline.rs (resume_joined_doc_syncs skips removed Spaces), packages/backend/src/lib.rs (startup resume wiring), packages/backend/src/sync/progress.rs (ReadSyncManager::is_running), packages/backend/tests/space_removal_restart.rs (new removal × restart integration tests), packages/backend/tests/{api_authorization,join_pipeline_tests}.rs ([AUTH-014] Spec citations), packages/backend/tests/blob_auth_security.rs (rebuild_blob_share_index call), specs/space-identity.md (SPACE-004 removal × restart contract; § Space Listing without the dead `meta:rootPath` premise), requirements/[User-story-106]space-removal-restart-contract.md (State Defined -> Implemented, criteria ticked), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Root-cause bugfix closing user story 106's acceptance criteria — startup resume re-registered removed Spaces because it walked `docs.list()` with no removal filter; no API, schema or policy change beyond the story's stated contract.
- Risk check: TDD — both new integration tests red before the fix (a removed Space still listed in sharesList after restart), green after; Story 85/103 restart regression tests stay green; full backend gate run locally (fmt, clippy --tests -D warnings, all backend tests, check-spec-ids/check-spec-links). The removal marker rides the existing `sync:` event stream (`AllSyncStopped`, dual-written at removal) — no schema change.
- Follow-up: the owner validates the contract choice (removed = gone after restart) in the PR; Story 106 closes to Done when the PR merges. The [AUTH-014] citations overlap Story 107 design item 1 — that item can be dropped there.
## 2026-10-31 — docs(requirements): correct Story 83 to Done after master verification

- Scope: requirements/[User-story-83]web-ui-terminology-dictionary.md (State Defined -> Done, Readiness records the evidence, Progress trimmed to what shipped), requirements/README.md (regenerated), requirements/[User-story-103]owner-restart-stalls-live-sync-on-live-hosts.md (prettier-only indent fix), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Backlog hygiene — the card read `Defined` although PR #68 shipped the story on 2026-10-28; docs-only state correction with no code, spec or dependency change.
- Risk check: No product code touched. Every Progress claim was re-verified against `origin/master`: the i18n dictionary files and accessor are present, 229 unit tests pass across 30 files, `pnpm lint` and `pnpm format:check` are clean, the banned-wording grep over `packages/web/src/client` is empty, and the ui-smoke finding 7/9/11 tests carry no `test.fail`.
- Follow-up: the functional e2e suite was not re-run here (it needs a compiled backend); the next full gate run covers it.
## 2026-10-31 — test(backend): three-peer scenarios — transitivity, swarm download, churn (Story 70)

- Scope: packages/backend/tests/three_peer_transitivity.rs (AC 1–4), packages/backend/tests/three_peer_swarm.rs (AC 5–6), packages/backend/tests/three_peer_churn.rs (AC 9), packages/backend/tests/common/three_peer.rs (shared helpers), packages/backend/tests/common/mod.rs, packages/backend/tests/multi_peer_download.rs (Spec citations), specs/authorization.md (§ Re-Share Transitivity, AUTH-015–018), specs/sync-reconciliation.md (§ Multi-Source Download, SYNC-002–005), requirements/[User-story-70]three-peer-scenario-tests.md (State Defined -> Partial, criteria ticked, findings), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Test-only, plus living-spec statements for behavior the specs left open — no production code and no API, schema or policy change.
- Risk check: The new scenarios pass locally (5 transitivity, 2 swarm, 1 churn; the 32 MiB case is `#[ignore]`d per the card's budget); fmt, clippy `--tests -D warnings` and the full backend suite stay green; `check-spec-ids` adds no findings (AUTH-014 uncited is pre-existing on master).
- Follow-up: share-path content delivery goes through the iroh-docs downloader, not the provider race — a product decision (Finding 1 on the card) is needed before AC 5's chunked half or AC 7 can bind.

## 2026-10-30 — fix(backend): joined spaces re-dial the owner after an owner restart (Story 103)

- Scope: packages/backend/src/handlers/join_pipeline.rs (neighbor watchdog started at redeem and at startup resume), packages/backend/tests/joiner_restart.rs (owner-restart regression test without joiner action), specs/sync-reconciliation.md (§ Watcher Restoration on Startup), requirements/[User-story-103]owner-restart-stalls-live-sync-on-live-hosts.md (State -> Partial, AC evidence), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Bugfix with a reproduced root cause — the joiner never re-dials a space whose live connection died; the fix is one bounded re-dial loop with no API, schema or policy change.
- Risk check: Regression test failed before the fix with the live signature and passes after; Story 85 restart tests stay green; full backend gate run locally. Node identity untouched.
- Follow-up: live two-host gate (3 of 3 owner-restart cycles) after the next deploy, then Story 103 and Story 85 close out to Done.

## 2026-10-30 — fix(tickets): Story 105 constraint update replaces the whole set

- Scope: packages/backend/src/domain/ticket_reducer.rs, packages/backend/src/domain/ticket_policy.rs, packages/backend/src/store/projection_cache.rs, packages/backend/src/handlers/tickets.rs, packages/backend/tests/{api_tickets,claim_security,reducer_tests,projection_cache_tests}.rs, specs/ticket-lifecycle.md (TLC-001/TLC-002), requirements/[User-story-105]ticket-constraint-update-replaces-whole-set.md (State Defined -> Implemented, criteria ticked), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Root-cause bugfix closing user story 105 acceptance criteria (constraint update dropped every non-max_uses constraint); no behavior beyond the story's stated criteria and its design section.
- Risk check: TDD — acceptance tests red before the fix, green after; full backend gate green locally (fmt, clippy --tests -D warnings, all backend tests, check-spec-ids/check-spec-links). Event-log compatibility is load-bearing and covered: the legacy `new_max_uses` payload still decodes and replays as a max-uses-only update (decode + projection tests).
- Follow-up: re-run the original live repro after the next deploy; close the card to Done with that evidence.

## 2026-10-30 — Story 101: state sweep after PR #96 merged

- Scope: requirements/[User-story-101]cross-ticket-entitlement-rejection-deterministic.md (State In Progress -> Implemented), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Backlog hygiene — the card still read "awaiting PR review" for a fix merged in PR #96; docs-only state correction.
- Risk check: no code touched; state and readiness checked against the merged PR and the night live gate.
- Follow-up: link a living spec and close out to Done.

## 2026-10-30 — Night 1 live gate: findings filed as Stories 103-105, Story 85 reopened as Partial

- Scope: requirements/[User-story-103]owner-restart-stalls-live-sync-on-live-hosts.md, requirements/[User-story-104]ui-smoke-waits-for-boot-before-nav.md, requirements/[User-story-105]ticket-constraint-update-replaces-whole-set.md (new Defined cards), requirements/[User-story-85]restart-stops-live-sync.md (State Done -> Partial with live evidence), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Requirements-only — story cards recording measured live-gate findings; no code, spec or script changes.
- Risk check: Zero runtime impact; no infrastructure identifiers in the cards (host-a/host-b only).
- Follow-up: Story 103 (owner-restart live-sync stall) is the priority fix; Story 85 closes again once Story 103's live gate passes.

## 2026-10-30 — docs(specs): Night 3 conformance audit truth fixes + Stories 106-109

- Scope: specs/space-identity.md, specs/ticket-lifecycle.md, specs/sync-reconciliation.md, specs/authorization.md, specs/ui-components.md, specs/watcher-behavior.md, packages/backend/src/fs/README.md, requirements/[User-story-106..109]*.md, requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Docs-only — spec text corrected to the current code (removal cascade, constraint wire shape, polling interval, progress field names, UI hook join format, dead heading refs, stale notes) and four Defined/Blocked story cards; no code change.
- Risk check: Every corrected statement was checked against the code path cited in the audit report (tracker task); `check-spec-ids.sh` unchanged (AUTH-014 still uncited, Story 107).
- Follow-up: Stories 106-108 ready; Story 109 awaits the owner's variant pick.

## 2026-10-30 — feat(scripts): no archived list or counters on the requirements dashboard

- Scope: scripts/generate-requirements-dashboard.sh, requirements/README.md (regenerated), requirements/[User-story-102]drop-archived-list-from-requirements-dashboard.md (owner's pick recorded, State -> Implemented, acceptance criteria ticked), docs/spdd-workflow-reference.md, spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Tooling tweak implementing Story 102 — generator output shape only; no runtime code changes.
- Risk check: `bash -n` clean; generator exits 0 and two consecutive runs are byte-identical (no timestamp), the regenerated README carries no archived rows or counters and is prettier-canonical, `spdd-archive.sh check` reports as before.
- Follow-up: rebase on PR #99 (atomic write, same script) at merge time; Story 102 close-out to Done after master verification.

## 2026-10-30 — Story 102: drop archived list from requirements dashboard card

- Scope: requirements/[User-story-102]drop-archived-list-from-requirements-dashboard.md, requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Requirements-only — one new Defined story card; no script or code changes.
- Risk check: Zero runtime impact; the presentation variant is left as an Open Question for the owner.
- Follow-up: Owner picks variant A/B/C; implementation rebases on PR #99.

## 2026-10-29 — test(backend): cover the joiner-restart tombstone row and close out Story 85

- Scope: packages/backend/tests/joiner_restart.rs (tombstone assertion after a joiner restart), requirements/[User-story-85]restart-stops-live-sync.md (State -> Done with the measured evidence in Readiness, acceptance criteria ticked), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: test-coverage extension for behavior already shipped in PR #72 plus docs-only story reconciliation; no production code change.
- Risk check: no source or spec files touched; the restart regression tests run green and the run is recorded in the Readiness line; prettier clean.
- Follow-up: the optional two-host live repro rides the next deploy.

## 2026-10-29 — story-state refresh: Story 80/81/82/92/19 synced with merged PRs

- Scope: requirements/[User-story-80]web-ui-tokens-control-sizing-and-overflow.md, requirements/[User-story-81]web-ui-modal-dialog-wrapper.md, requirements/[User-story-82]web-ui-drawer-navigation.md, requirements/[User-story-92]living-docs-conformance.md, requirements/[User-story-19]dependabot-security-alert-triage.md, requirements/[User-story-100]story-80-closeout-header-nav-card-presentation.md (new follow-up card), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Requirements-only — State/Readiness refresh against the merged PRs (#64, #66, #67, #70, #82, #83) and live GitHub state (dependabot alerts), with first-hand verification evidence recorded in the cards, plus one new card for the Story 80 acceptance gaps the verification surfaced. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; every state change is backed by a dated measurement or a GitHub state read, and no card is closed without its evidence.
- Follow-up: Story 100 carries the Story 80 acceptance gaps (mobile header height, desktop nav tap height, share-card path/ID presentation) to implementation; Story 19 keeps its GitHub alert-dismissal close-out (manual UI action).

## 2026-10-29 — Story 87: design comparison for re-issued entitlement expiry

- Scope: requirements/[User-story-87]reissued-entitlement-expiry-projection.md
- Why lightweight: Requirements-only — the design comparison and recommendation for the two fix variants, recorded on the story card at the owner's request. No runtime code changes and no variant chosen.
- Risk check: Zero runtime impact. Pure documentation; the failing repro tests pin the defect behavior and are held back with the fix so no red tests land on master.
- Follow-up: The owner picks the variant (A per-entitlement window vs B ticket window reset on re-issue); implementation follows as a full-SPDD change and unblocks Story 13 AC2.

## 2026-10-29 — Story 99: availability after origin departure card

- Scope: requirements/[User-story-99]availability-after-origin-departure.md
- Why lightweight: Requirements-only — one new Draft user story card proposed from the Chorrent/ringdrop cross-project comparison (Chorrent swarm resilience). No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; the availability vs purge/retention tension is flagged as the main design risk.
- Follow-up: Owner prioritization; if picked, analysis alongside Stories 86 and 91 before implementation.

## 2026-10-29 — Story 98: per-peer content catalog card

- Scope: requirements/[User-story-98]accessible-content-catalog.md
- Why lightweight: Requirements-only — one new Draft user story card proposed from the Chorrent/ringdrop cross-project comparison (ringdrop catalog ALPN). No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; the card states the deny-before-payload and no-leak constraints up front.
- Follow-up: Owner prioritization; if picked, decide protocol placement (new ALPN vs entitlement-claim extension) in analysis first.

## 2026-10-29 — Story 97: peer groups as grant targets card

- Scope: requirements/[User-story-97]peer-groups-as-grant-targets.md
- Why lightweight: Requirements-only — one new Draft user story card proposed from the Chorrent/ringdrop cross-project comparison (ringdrop rings). No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; open design decisions are recorded as Open Questions, not decided here.
- Follow-up: Owner prioritization; if picked, an analysis pass (group scope, Story 88 interaction, permission vocabulary) before implementation.

## 2026-10-29 — Story 96: configurable iroh relay card

- Scope: requirements/[User-story-96]iroh-relay-configuration.md
- Why lightweight: Requirements-only — one new Draft user story card proposed from the Chorrent/ringdrop cross-project comparison. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; the card records verified current behavior and open questions only.
- Follow-up: Owner picks or declines the card; if picked, a design pass then full SPDD for the implementation.

## 2026-10-28 — docs(spdd): close out Story 95 with fixture evidence

- Scope: requirements/[User-story-95]advisory-fire-recording-and-fp-rate.md (State -> Done with the fixture evidence in Readiness, acceptance criteria ticked), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: docs-only reconciliation of the story with what this PR implements; no code change.
- Risk check: no source or spec files touched; the 11-scenario fixture run and the scripts/advisory-fire-rate.sh output are recorded in the Readiness line; prettier clean.
- Follow-up: none.

## 2026-10-28 — docs(ui): spec the boot shell and drawer navigation

- Scope: specs/ui-components.md (new "App Shell and Drawer Navigation" chapter: UISHELL-001…005 for the boot sequence and the shared header/navigation source, NAVDRAW-001…007 for the drawer contract, every statement bound to a named test), packages/web/e2e/ui-smoke.spec.mts and packages/web/src/client/components/**tests**/AppNav.test.mts (comment-only `Spec:` citations naming the bound tests).
- Why lightweight: living-docs chapter for the shell behavior PR #82 introduces (Story 94 follow-up) plus the Story 68 statement-ID binding; the test-file diff is comment-only `Spec:` lines with no assertion or behavior change.
- Risk check: `bash scripts/check-spec-links.sh` green (49 normative statements, 49 IDs, all cited by tests, no duplicate or dangling IDs); AppNav unit 8/8 green; prettier clean on the touched files; no source files touched.
- Follow-up: none — the boot-shell/drawer spec gap flagged in PR #82's notes is closed by this chapter.

## 2026-10-28 — fix(web): render the nav shell while the startup probe is pending

- Scope: packages/web/src/client/main.mts (mount BootShell before the startup auth probe settles and swap in the app or the gate on settle), packages/web/src/client/components/AppHeader.tsrx + BootShell.tsrx (new shared banner and boot shell), components/AppNav.tsrx (`disabled` renders deferred sections disabled), App.tsx (uses AppHeader), tailwind.css (disabled nav item), packages/web/e2e/ui-smoke.spec.mts (shell-aware `openNavIfCollapsed`, findings 8/11 moved out of the known-defects group, two regression tests), packages/web/playwright.config.mts (60 s test timeout for live runs), requirements/[User-story-94]mobile-drawer-nav-unreachable-live.md (State, reconciled root cause), requirements/README.md (regenerated).
- Why lightweight: root-cause bugfix for Story 94 (drawer nav unreachable while the app is still checking) plus its regression tests; no domain, API, sync or permission logic.
- Risk check: local `e2e:ui-smoke` green against a stack running this bundle (39 passed, 10 project-skips); live `e2e:ui-smoke` green on both hosts in both projects; web unit 220 + integration 28 green; `build:web` (tsrx-tsc type-check + vite) green; no backend code touched, so backend gates are unaffected.
- Follow-up: Done after merge; the remaining tree-wide live-hostname mentions (Story 72, Story 75, spdd/analysis/ui-redesign/redesign-proposal.md) are tracked on the board.

## 2026-10-28 — docs(spdd): record story 93 implementation evidence

- Scope: requirements/[User-story-93]expiry-sweep-recascades-terminal-entitlements.md (State: Implemented, per-criterion evidence in the acceptance criteria and Readiness, implementation note in Design), requirements/README.md (regenerated).
- Why lightweight: docs-only story-card reconciliation after the fix landed; no source, test, or behavior change.
- Risk check: evidence names the tests that verify each criterion (`expiry_cascade_runs_once_per_entitlement`, `claimed_entitlement_past_access_window_cascades_once`, `expiry_terminal_marker_survives_projection_rebuild`); AC3 is explicitly left open pending the live run rather than ticked on local evidence.
- Follow-up: close story 93 to Done after the deployed activity stream is observed quiet for an hour.

## 2026-10-28 — fix(backend): cascade entitlement expiry exactly once

- Scope: packages/backend/src/domain/ticket_reducer.rs (new `TicketEvent::EntitlementExpired` marker event, no-op transition in every ticket state), packages/backend/src/domain/events.rs (event type string), packages/backend/src/store/entitlement_store.rs and packages/backend/src/store/projection_cache.rs (projection derives `expiry_cascade_done` from the event log and marks the entitlement `Expired`; `next_entitlement_expiry` schedules only future deadlines), packages/backend/src/services/share_service.rs (constructor), packages/backend/src/services/peer_service.rs (sweep skips already-processed entitlements and emits the marker before recording the activity event), specs/authorization.md (AUTH-011..013), specs/ticket-lifecycle.md (§ Ticket Expiry Cleanup), regression tests in packages/backend/tests/api_grants.rs, packages/backend/tests/projection_cache_tests.rs, packages/backend/tests/reducer_tests.rs.
- Why lightweight: root-cause bugfix closing user story 93 acceptance criteria (the sweep re-cascaded terminal entitlements and re-logged them every cycle); no behavior beyond the story's stated AC.
- Risk check: the marker is event-log-sourced so it survives projection rebuilds; exactly-once verified by `expiry_cascade_runs_once_per_entitlement`, `claimed_entitlement_past_access_window_cascades_once`, `expiry_terminal_marker_survives_projection_rebuild`; the wake-schedule busy-spin is covered by `next_entitlement_expiry_skips_spent_claimed_deadlines` with regression guard `next_entitlement_expiry_tracks_pending_deadline`; reducer and event round-trip covered in reducer_tests. Gate: `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `pnpm test:backend` (458 passed, 9 skipped) all green.
- Follow-up: story 87 (re-issued entitlements inherit the original expiry) stays open — its stuck-expired records now cascade once and go quiet; story 93 AC3 (live activity stream over an hour) needs the deployed run.


## 2026-10-28 — docs(spdd): renumber the duplicate Story 68 card (living docs) to Story 92

- Scope: `requirements/[User-story-68]living-docs-conformance.md` renamed to `requirements/[User-story-92]living-docs-conformance.md` (H1 follows), cross-references updated in `requirements/[User-story-70]three-peer-scenario-tests.md`, `requirements/[User-story-71]cross-os-path-policy.md`, `requirements/[User-story-78]fe-api-response-validation.md`, `spdd/analysis/GGQPA-XXX-202610241200-[Analysis]-living-docs-conformance.md`, `spdd/analysis/GGQPA-XXX-202610250035-[Analysis]-cross-os-path-policy.md`, `spdd/prompt/GGQPA-XXX-202610241200-[Feat]-living-docs-conformance.md`, `spdd/review/conformance-audit-2026-10-28.md`, older waiver entries, `requirements/README.md` (regenerated).
- Why lightweight: docs-only ID-collision fix (owner review request on PR #73); no source, test, or behavior change.
- Risk check: Story 68 keeps its first claimant (the control-plane card, created 2026-10-24 02:35 and opened as PR #29 before the living-docs card was created at 12:19); every `Story 68`/`[User-story-68]` reference to the living-docs card now reads Story 92, control-plane references are untouched, and the dashboard shows unique story numbers.
- Follow-up: none — the `[User-story-68]` ID collision noted in the 2026-10-28 archival entry is resolved.

## 2026-10-28 — docs(spdd): record story 13 evidence, file defects 87-90

- Scope: `requirements/[User-story-13]ticket-re-sharing-with-entitlement-isolation.md` (live-gate evidence in Readiness, state → Blocked on Story 87), new defect/ops cards `requirements/[User-story-87..90]*.md`, `requirements/README.md` (regenerated).
- Why lightweight: docs-only — evidence recording and backlog cards from a verification run; no source, test, or behavior change.
- Risk check: evidence measured live 2026-10-28 (two-host deployment + throwaway third node; all test artifacts cleaned up, pre-gate baseline restored); cards carry the measured behavior, impact and acceptance criteria; dashboard regenerates.
- Follow-up: Story 16's dead conflict buttons are fixed separately (code change + regression tests).

## 2026-10-28 — docs(spdd): close out stories 28 and 43 with measured evidence

- Scope: `requirements/[User-story-28]spdd-ai-first-workflow-guardrails.md`, `requirements/[User-story-43]ci-minutes-budget-reduction.md` (State: Implemented → Done with evidence in Readiness), `requirements/README.md` (regenerated).
- Why lightweight: docs-only state close-out under the story-state rule; no source, test, or behavior change.
- Risk check: evidence measured 2026-10-28 (hook exit codes for the guardrails; ci.yml job/step/cache inventory and the 2026-10-24 green-run wall-clock for the CI budget); dashboard regenerates with 15 awaiting verification.
- Follow-up: stories 13 and 16 close on live-gate and e2e evidence (in progress); the exhausted Actions minutes are a separate operational decision.

## 2026-10-28 — docs(spdd): define story-state semantics and implement close-out visibility

- Scope: `docs/spdd-workflow-reference.md` (state table, transitions, verification surfaces), `scripts/spdd-common.sh` (distinct badge for `Implemented`), `scripts/generate-requirements-dashboard.sh` (legend, awaiting-verification footer count), `scripts/spdd-archive.sh` (`check` reports implemented stories past the cutoff), `requirements/README.md` (regenerated).
- Why lightweight: documentation of existing semantics plus dashboard/CLI visibility; no source, test, or behavior change.
- Risk check: `bash -n` clean on all touched scripts; the dashboard regenerates (53 active, 17 awaiting verification, 30 archived); `spdd-archive.sh check` reports 0 archivable and 4 implemented awaiting close-out, matching the cards past the cutoff.
- Follow-up: close out the Implemented cards that predate this rule (13, 16, 28, 43) with measured evidence or an explicit Deferred/Blocked reason.

## 2026-10-28 — fix(web): wire per-conflict resolution buttons and surface conflict timestamps

- Scope: packages/web/src/client/components/ShareDetails.tsrx (per-conflict keep_local/keep_remote/keep_both buttons bound with `onClick` instead of the inert `click` attribute; conflict rows render created/updated timestamps), packages/web/src/client/i18n/{en,pl}.mts (details.conflictTimes label), packages/backend (SyncConflictRecord + GET /api/shareConflicts expose createdAt/updatedAt; regenerated OpenAPI/zod/type artifacts), specs/sync-reconciliation.md (API field list), regression tests in packages/web/src/client/components/**tests**/ShareDetails.test.mts and packages/backend/tests/api_conflicts.rs.
- Why lightweight: root-cause bugfix closing user story 16 acceptance criteria (dead button bindings from a wrong Ripple event attribute, missing conflict timestamps); no scope beyond the story.
- Risk check: additive API response fields only, no state-machine or protocol change; OpenAPI/zod/type artifacts regenerated in the same commit. Verified: web unit suite 220/220, backend lib 174/174 plus api_conflicts 6/6 (keep_remote, keep_both, missing-remote-entry 400, resolve-all failedCount), clippy -D warnings clean, and a real-stack headless-Chromium run where the Keep Local button POSTs /api/conflicts/resolve and the row disappears.
- Follow-up: none for code; story card close-out is a separate docs change.

## 2026-10-28 — chore(spdd): archive the finished-story backlog and old waiver entries

- Scope: `scripts/spdd-archive.sh` (waiver-log parsing and link-rewrite fixes), 30 `requirements/[User-story-*]` cards moved to `spdd/archive/User-story-*/`, 55 old waiver entries moved to `spdd/archive/lightweight-waiver-2026-05.md`, entry template moved to `spdd/template/lightweight-waiver-entry.md`, `requirements/README.md` regenerated.
- Why lightweight: mechanical run of the existing archival tooling plus small shell fixes — no source, test, or behavior change.
- Risk check: `spdd-archive.sh check` reports nothing archivable afterwards; every relative markdown link in the tree resolves (only pre-existing broken links in `spdd/analysis/0*-*.md` remain); the dashboard renders 53 active / 30 archived; a second `waivers` run is a no-op.
- Follow-up: three non-markdown `Spec:` references still name pre-archive paths (`packages/backend/tests/multi_peer_download.rs`, `packages/backend/tests/common/test_download_cluster.rs`, `scripts/leann-rebuild.sh`); the two `[User-story-68]` cards remained an ID collision (resolved later 2026-10-28: living-docs card renumbered to Story 92).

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
- Why lightweight: Report-only tooling (Story 92 migration step 4, without the gate). check-spec-ids.sh keeps its coverage report and now also lists IDs defined twice, ID prefixes used in more than one spec file, IDs no `Spec:` test citation names (except **Not met:** statements) and citations of IDs no spec defines; code spans, fenced code and specs/conformance-audit.md are not scanned, and table rows count as separate statements. `--strict` exits 1 on any finding for the step 6 gate; nothing calls it yet. No product code.
- Risk check: on master it reports 15/15 statements ID'd, no duplicates or shared prefixes, 4 IDs cited by tests and 11 uncited (bound only by the spec's "Bound test:" lines), no unknown citations; a fixture with a duplicate, a cross-file prefix, a **Not met:** statement, an unknown citation, a code-span and fenced keyword and table rows produced each expected line. Default exit code stays 0.
- Follow-up: Story 92 step 4 — add `[ID]` lists to the tests that prove the 11 uncited IDs; step 6 — call `check-spec-ids.sh --strict` from `scripts/check-spec-links.sh`.

## 2026-10-27 — docs(spdd): state the living-spec conventions

- Scope: docs/spdd-workflow-reference.md, .github/copilot-instructions.md
- Why lightweight: Docs only. Consolidates the spec conventions that Story 92 and the existing specs already follow (BCP 14 keywords in capitals, bold append-only statement IDs, `Spec: … [ID]` test citations, **Not met:** for tracked gaps, lifecycle matrices with a restart column, trust boundaries, Mermaid diagrams) into one section of the canonical workflow doc; the always-on test-annotation rule gains the ID list in place.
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
- Why lightweight: Story 92 traceability — comment-only `/// Spec:` annotations binding the two test files (SEC-005 blob auth, remote claim enforcement) to specs/authorization.md sections. No behavior change.
- Risk check: `scripts/check-spec-links.sh` now reports all files linked (9 + 4 links); `cargo check --tests` clean; the annotated tests are unchanged.

## 2026-10-25 — docs(specs): ID the literal MUST/SHOULD statements + add check-spec-ids.sh (Story 92 step 1+3)

- Scope: specs/authorization.md, specs/space-identity.md, scripts/check-spec-ids.sh (new)
- Why lightweight: Docs + tooling only (Story 92 migration steps 1 and 3 for the literal-RFC-keyword set). Adds stable IDs to the 5 literal MUST/MUST NOT statements (AUTH-001/002, SPACE-001/002/003) and an audit-only `check-spec-ids.sh` that reports ID coverage. No behavior change — labels only.
- Risk check: `./scripts/check-spec-ids.sh` reports 7/7 literal statements ID'd (5 new + WEBPROXY-001/002), 0 unbound. Block-based detection verified against multi-line statements. Declarative statements remain for the audit walk (Story 92).

## 2026-10-25 — docs(specs): add the conformance-audit checklist (Story 92 step 4)

- Scope: specs/conformance-audit.md (new)
- Why lightweight: Docs-only living-doc addition — the repeatable spec-vs-code review checklist (Story 92 migration step 4), seeded with the two spec-gap findings from Story 70 (joiner re-share, revocation cascade) as CONFORM-001/002. No code change; the disputed semantics are recorded as findings for the owner to decide, not codified here.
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

## 2026-10-28 — Story 86: share purge gap card

- Scope: requirements/[User-story-86]purge-share-end-to-end.md
- Why lightweight: Requirements-only — one new user story card capturing the `shareRemove` purge gap reported from the two-host deployment (2026-10-28). No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; the card only records observed behaviour and a proposed outcome.
- Follow-up: The purge/unjoin implementation will use full SPDD (new API semantics + destructive data handling).

## 2026-10-28 — Story 91: peer-side counter-measure for propagated destructive operations (analysis card)

- Scope: requirements/[User-story-91]peer-opt-out-of-destructive-operations.md, requirements/[User-story-86]purge-share-end-to-end.md, requirements/README.md
- Why lightweight: Requirements-only — one new analysis-scoped user story card (owner request on PR #73: a peer should be able to choose not to apply propagated removals / destructive operations) plus a cross-reference from Story 86 and a regenerated dashboard. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation. State `Deferred` (low priority) and scope limited to a broader analysis, per the owner's instruction to plan this only and think about the approach.
- Follow-up: the analysis deliverable (`spdd/analysis/`) when the card is picked up; it feeds Story 86's owner-purge-propagation decision.

## 2026-10-28 — fix: regenerate requirements/README.md after bad merge (PR #73)

- Scope: requirements/README.md
- Why lightweight: Generated-file fix requested in PR #73 review — the dashboard had a bad merge (duplicated done-story rows for 1-12 in the active index and two conflicting footer lines). Resolved by rerunning `scripts/generate-requirements-dashboard.sh`; no manual edits. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; diff is exactly the 12 spurious rows and the stale footer removed.
- Follow-up: none.

## 2026-10-28 — fix: renumber peer opt-out card to Story 91 (PR #73)

- Scope: requirements/[User-story-91]peer-opt-out-of-destructive-operations.md, requirements/[User-story-86]purge-share-end-to-end.md, requirements/README.md
- Why lightweight: Requirements-only renumber resolving a story-number collision with master's Story 87 (re-issued entitlements, PR #77); cross-references and regenerated dashboard included. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation and numbering.
- Follow-up: none.

## 2026-10-30 — fix: drop duplicated footer in requirements dashboard (PR #96)

- Scope: requirements/README.md
- Why lightweight: Generated-file fix flagged in PR #96 review — the Story 101 row was added with a second, appended footer line instead of replacing the stale one (67-active then 68-active). Resolved by rerunning `scripts/generate-requirements-dashboard.sh`; no manual edits. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; diff is exactly the stale footer line removed.

## 2026-10-30 — fix: write the requirements dashboard atomically

- Scope: scripts/generate-requirements-dashboard.sh
- Why lightweight: Bugfix for a reproducible corruption: two concurrent generator runs (pre-commit hook + a manual run) interleave the truncate-then-append writes and duplicate whole sections of requirements/README.md (a second Story Index table and footer line — seen on PR #93, PR #95 and previously on PR #73). The script now builds the dashboard in a per-process temp file and renames it into place.
- Risk check: Single-run output is byte-identical to the previous script (verified modulo the timestamp line); only the write path changes. A concurrency stress test (8 pairs of parallel runs) produces a clean file every time, where the previous script corrupted it on the first pair. No runtime code changes.
- Follow-up: none.

## 2026-10-30 — fix: drop the duplicated dashboard footer in requirements/README.md (PR #95)

- Scope: requirements/README.md
- Why lightweight: The toolchain PR's dashboard regeneration appended a second footer line instead of replacing the previous one (two concurrent generator runs interleaved their non-atomic writes; reproduced locally). This reruns `scripts/generate-requirements-dashboard.sh` against a clean file. No manual edits, no runtime code changes.
- Risk check: Zero runtime impact. Pure generated documentation; the diff removes exactly the stale duplicate footer.
- Follow-up: the generator's non-atomic write is fixed in the `fix/dashboard-generator-atomic-write` branch.
