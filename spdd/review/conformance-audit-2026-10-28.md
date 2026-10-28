# Conformance Audit — First Execution (2026-10-28)

Record of the first run of `specs/conformance-audit.md` § "The Checklist",
executed during Story 92 (living docs conformance). Per the checklist, findings
are logged with `CONFORM-NNN` numbers in `specs/conformance-audit.md` §
"Findings Log" (this record references them; closed findings are archived under
`spdd/review/`).

Scope: `specs/*.md` (the conformance-audit checklist itself excluded), the
statement-ID/checker tooling, and the sections Story 92 touches.

## Step 1 — ID coverage run

`bash scripts/check-spec-ids.sh` (now also invoked at the end of
`scripts/check-spec-links.sh`):

- Normative statements (MUST/SHOULD): 37 — 37 with a stable ID, 0 without.
- IDs defined more than once: none.
- ID prefixes used in more than one spec file: none.
- IDs no test cites: none.
- Test citations of IDs no spec defines: none.

No findings. (Statements without IDs and shared prefixes stay report-only until
the Story 92 step 6 hard gate.)

## Step 2 — Lifecycle-matrix cell sampling

Matrices sampled: `specs/ticket-lifecycle.md` (status table), the Entitlement
Lifecycle Matrix (`specs/authorization.md`), the Share Sync Lifecycle Matrix
(`specs/sync-reconciliation.md`).

- Every `restart` column cell traced: entitlement state is event-replay state
  (`packages/backend/tests/api_authorization.rs`
  `startup_rebuilds_auth_from_peer_events_without_trusted_peer_file`,
  `packages/backend/tests/entitlement_tests.rs`,
  `packages/backend/tests/event_store_tests.rs`); share sync resumes via
  `packages/backend/tests/joiner_restart.rs`
  `joiner_restart_resumes_doc_sync` and § "Watcher Restoration on Startup".
- One non-restart cell per row traced to its named module (claim:
  `claim_security.rs`, `join_pipeline_tests.rs`, `api_authorization.rs`;
  sweep-tick: `api_grants.rs` `entitlement_expiry_cascades_grants_via_enforcement`
  and `enforcement_loop_fires_at_deadline`; watcher-event:
  `packages/backend/src/fs/watcher.rs` unit tests; grant-lookup:
  `blob_auth_security.rs`).
- Cell execution was not performed in this run (task constraint: no cargo
  builds in this worktree); sampling was statement → code → test reading.

Every cell names a bound test module. The `exhausted` × `claim` cell surfaced
CONFORM-003.

## Step 3 — Trust-boundary walk

- **TB-DOC-KEY** (`specs/sync-reconciliation.md` § "Peer Path Safety"): the v2
  wire-path grammar (`SafeRelativePath::parse`) and containment (`SafeRoot`)
  exist and run before any filesystem touch
  (`packages/backend/src/sync/apply.rs`); rejected keys become sync conflicts
  (`share_service.rs` records `FsApplyResultKind::Error` as
  `ConflictKind::FileSystemApplyError`). Contract matches the code.
- **TB-WEB-PATH** (`specs/web-infrastructure.md`): `resolveStaticFile` in
  `packages/web/src/server.mts` decodes, rejects NUL, resolves, then checks
  realpath containment of `public/`; everything else 404s per "Unknown
  Routes". Contract matches the code.
- **TB-BLOB** (`specs/authorization.md` § "Blob-Level Authorization"):
  `packages/backend/src/blob_auth.rs` denies every (hash, requester) pair that
  is not (tracked hash, projected grant) or on `InternalBlobAllowList`, and
  store errors deny. Contract matches the code.

No contract-vs-code gaps found.

## Step 4 — Spec → code → test trace (7 sampled IDs)

- AUTH-001 → `handlers/join_pipeline.rs::validate_entitlement` +
  `protocol/entitlement_claim.rs` → `claim_security.rs`, `api_authorization.rs`
- AUTH-004 → Cedar `context.useCount < max` in `domain/ticket_policy.rs` + the
  claim paths → `claim_security.rs`, `domain::ticket_policy::tests`
- DOC-KEY-006 → `sync/safe_root.rs` symlink refusal → `sync/safe_root::tests`
- SPACE-001 → reconciler collision blocks the Create action →
  `mirror_reconciliation.rs`
- WEBHOST-001 → `parseWebHost` in `server.mts` → `server.test.mts`
- WEBGATE-002 → zod validation in `api-rest.ts` → `api-rest.test.mts`,
  `adminToken.test.mts`
- WEBPATH-001 → `resolveStaticFile` in `server.mts` → `server.test.mts`

All three hops name each other for each sampled ID.

## Findings

- CONFORM-001 (open, carried from Story 70) — joiner re-share is unspecified.
- CONFORM-002 (open, carried from Story 70) — revocation cascade is unspecified.
- CONFORM-003 (new, this run) — the replay-resistance row's "(within
  `max_uses`)" rejoin cap is stale; the bound grantee's re-claim is idempotent
  and uncapped in code.

Next run: quarterly at minimum, or after the next change to `specs/`,
`packages/backend/src/protocol/`, or the sync / authorization code paths.
