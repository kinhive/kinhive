# User Story 92: Living Docs Conformance

## Status

- State: Implemented
- Readiness: Implemented on branch `docs/living-docs-conformance` (PR open). Landed: IDs + test bindings for the hard-gate statements (AUTH-001/002, SPACE-001..003) and for the touched sections (AUTH-003..010, SYNC-001, WEBPATH-001), the Entitlement Lifecycle Matrix, the Share Sync Lifecycle Matrix, the TB-DOC-KEY / TB-WEB-PATH / TB-BLOB contract sections, `scripts/check-spec-ids.sh` wired into `scripts/check-spec-links.sh` (duplicate / uncited / dangling IDs fail), and `specs/conformance-audit.md` with its first execution recorded at `spdd/review/conformance-audit-2026-10-28.md` (findings CONFORM-001..003). Not verified here: AC 9's full gate — `pnpm test:backend` and `pnpm check:openapi:generated` were not run (this worktree runs no cargo builds; the pre-commit rust hooks cover fmt/clippy/lib-tests instead). Step 6 (hard-gate flip for unnumbered statements; fixing the CONFORM findings) intentionally stays out of scope.
- Related: Story 8 (living specification documents — the traceability foundation this story hardens), Story 41 (advisory SPDD lint), Story 6 (continuous authorization enforcement), Story 9 (smart entitlement expiry enforcement), Story 11 (watcher initial-scan gate)

## Story

As a maintainer debugging Kinhive in production at night,
I want the living specs (`specs/*.md`) to carry stable normative statement IDs bound to tests, lifecycle matrices with a restart column, explicit trust-boundary contracts, and a recurring conformance audit,
so that a bug can be found by reading the docs and diagrams alone — before it is found in production.

## Problem

A night of production debugging found real bugs in three distinct classes, and in every class the docs failed to be the instrument that could have caught the bug earlier:

1. **Ambiguous spec text (class a).** `specs/authorization.md` § "Entitlement Claim Flow" step 5 says use-count exhaustion denies "further claims" and "does not invalidate the grant of an already-claimed join", while `specs/authorization.md` § "Periodic Authorization Enforcement" step 1 says "Use-count exhaustion is not expiry: it gates new claims only and never cascades into grant revocation". Meanwhile `specs/ticket-lifecycle.md` § "Ticket Statuses" maps the ticket status `Claimed` to "All entitlement uses exhausted", and `TicketStatus` in `packages/backend/src/domain/ticket_policy.rs` has no `Exhausted` variant at all (`Pending`, `Claimed`, `Expired`, `Revoked`). Whether an exhausted entitlement is also rejected at claim-flow step 1 ("be pending, and not expired/revoked") cannot be answered from the prose alone.
2. **Code drift from a correct spec (class b).** The remote entitlement-claim ALPN (`packages/backend/src/protocol/entitlement_claim.rs`, `ENTITLEMENT_CLAIM_ALPN`) once accepted claims without ever evaluating the entitlement's Cedar policy, although `specs/authorization.md` § "Entitlement Claim Flow" step 4 requires exactly that ("The entitlement's Cedar policy is evaluated"). The spec was right, the code was wrong, and nothing in the toolchain compares the two. (The evaluation exists today — the module carries the comment "Spec: Entitlement Claim Flow step 4 — the remote path enforces the same Cedar policy as the local join path" — but it was found in production, not by reading.)
3. **Spec silence (class c).** No spec has a restart/recovery lifecycle section (only fragments: `specs/sync-reconciliation.md` § "Watcher Restoration on Startup", `specs/authorization.md` § "Whitelist and Trust Persistence"); the blob-level authorization rules that exist in `specs/authorization.md` § "Blob-Level Authorization" (provenance `kinhive-review-2026-10 SEC-005`) carry no statement IDs and no test bindings; and no spec states a validation contract for peer-supplied doc keys, which flow straight from iroh-docs entries into filesystem paths (`packages/backend/src/sync/apply.rs` does `root_path.join(&relative_path)` on a path parsed from a `file:` doc key in `packages/backend/src/services/share_service.rs`).

Compounding this, the traceability tooling is one-directional: `scripts/check-spec-links.sh` only verifies that each backend test file contains at least one `/// Spec: specs/<section>.md § "<heading>"` annotation. Nothing verifies that each spec statement has a test, and `packages/backend/tests/claim_security.rs`, `packages/backend/tests/blob_auth_security.rs` and `packages/backend/tests/joiner_restart.rs` currently carry zero `Spec:` annotations. The external audit (`kinhive-review-2026-10`, 46 findings, several found purely by reading spec drift) proved that doc reading finds bugs — the repo just does not do it on a cadence.

## Desired Outcome

1. **Normative statement IDs.** Every MUST/SHOULD statement in `specs/*.md` gets a stable ID and a bound test:
   - ID format `[PREFIX-NNN]`, one prefix per spec file: `AUTH-` (`specs/authorization.md`), `SYNC-` (`specs/sync-reconciliation.md`), `TICKET-` (`specs/ticket-lifecycle.md`), `WATCH-` (`specs/watcher-behavior.md`), `SPACE-` (`specs/space-identity.md`), `ENDPOINT-` (`specs/endpoint-runtime.md`), `WEB-` (`specs/web-infrastructure.md`), `UI-` (`specs/ui-components.md`). IDs are append-only — an ID is never reused or renumbered, even if its statement is later reworded.
   - Each ID carries a bound test: the `/// Spec:` annotation gains an optional ID list, e.g. `/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-001, AUTH-003]`, binding the test to specific statements. The bound test is named at the level of its module (e.g. `packages/backend/tests/claim_security.rs`) in the planning artifacts; exact `#[test]` function names are fixed at implementation time inside that module.
   - The five literal RFC-keyword statements get IDs first (they are the hard gate): `specs/authorization.md` lines 81 and 83 (claim-flow steps 1 and 3) and `specs/space-identity.md` lines 122–124 (local-only file conflict rule). Declarative normative statements ("is denied only when", "fail closed") get IDs as the audit walks each section — the audit checklist drives this outward coverage.
   - A new `scripts/check-spec-ids.sh` extracts IDs from `specs/*.md` and referenced IDs from `Spec:` annotations across `packages/backend/tests/` and `packages/web/src/`, and fails when any spec ID has zero referencing tests, when a test references an ID that does not exist, or when an ID is defined more than once. It is invoked at the end of `scripts/check-spec-links.sh`, so `pnpm check:spec-links` (and therefore `pnpm test:ci` in `package.json`) runs both directions of the check.
2. **Lifecycle matrices per subsystem.** Each matrix is a state × event table whose cells name the enforced effect and the test module that proves it:
   - **Entitlement lifecycle** in `specs/authorization.md`: states `pending` / `claimed` / `exhausted` (derived: `use_count >= max_uses`, not a `TicketStatus` variant) / `expired` / `revoked` × events `claim` / `sweep-tick` (the periodic enforcement cycle of § "Periodic Authorization Enforcement", `AUTH_ENFORCEMENT_INTERVAL_SECS`) / `restart` / `grant-lookup`. The matrix must settle class-(a) ambiguity explicitly: exhaustion gates new claims only; expiry additionally cascades to grant revocation; `restart` restores state by event replay (`specs/authorization.md` § "Whitelist and Trust Persistence", `rebuild_blob_share_index` in `packages/backend/src/services/share_service.rs`).
   - **Share sync lifecycle** in `specs/sync-reconciliation.md`: states `joined` / `live-sync` / `resumed` × events `join` / `restart` / `watcher-event`, aligned with the phases of § "Read-Only Mirror Sync Lifecycle" (`discovering-local-state` → `fetching-manifest` → `applying-plan` → `completed` | `error`). The `restart` column must state the resume behavior proven by `packages/backend/tests/joiner_restart.rs` and the startup restoration in § "Watcher Restoration on Startup".
3. **Trust-boundary sections** wherever peer/remote data reaches disk or screen, each stating the validation contract (what is checked, what happens on violation):
   - **TB-DOC-KEY** — peer-supplied doc keys → filesystem paths (`file:` keys parsed in `packages/backend/src/services/share_service.rs`, applied in `packages/backend/src/sync/apply.rs` via `root_path.join(&relative_path)`): key payload must be a non-empty relative path with no parent/absolute/rooted components; the normalized path must remain under the share root; violations are recorded as sync conflicts and never written.
   - **TB-WEB-PATH** — web request paths → static files (`packages/web/src/server.mts`, `resolveStaticFile`; `specs/web-infrastructure.md` § "Express Proxy Server"): decoded path resolves inside the `public/` directory after canonicalization (realpath containment), everything else 404s per § "Unknown Routes".
   - **TB-BLOB** — blob requests → authorization (`specs/authorization.md` § "Blob-Level Authorization", `packages/backend/src/blob_auth.rs`): deny-by-default per hash, allowed only via a projected peer grant for a share referencing the hash, `InternalBlobAllowList` escape hatch, fail closed on store errors, index rebuilt from persisted doc manifests before the router accepts connections.
4. **Conformance-audit cadence.** A new living doc `specs/conformance-audit.md` defines a repeatable spec-vs-code review checklist in the spirit of `kinhive-review-2026-10` (46 findings, several from reading spec drift): quarterly at minimum and after any change to `specs/`, `packages/backend/src/protocol/`, or the sync/authorization paths; steps cover ID coverage run, lifecycle-matrix cell sampling (every `restart` cell at least once), trust-boundary walk, and a spec→code→test trace for N sampled IDs; findings are numbered `CONFORM-NNN` and archived under `spdd/review/`.

## Migration Plan

1. Number the five existing RFC-keyword statements in `specs/authorization.md` and `specs/space-identity.md`; add the ID registry/anchors and bind them to test modules (`packages/backend/tests/api_authorization.rs`, `packages/backend/tests/mirror_reconciliation.rs`).
2. Add the entitlement lifecycle matrix to `specs/authorization.md` and the share sync lifecycle matrix to `specs/sync-reconciliation.md`, resolving the exhaustion-vs-expiry wording so all three existing statements (`specs/authorization.md` § "Entitlement Claim Flow" step 5, § "Periodic Authorization Enforcement" step 1, `specs/ticket-lifecycle.md` § "Ticket Statuses") say the same thing.
3. Add the trust-boundary sections (TB-DOC-KEY to `specs/sync-reconciliation.md`, TB-WEB-PATH to `specs/web-infrastructure.md`, TB-BLOB as a contract restatement inside `specs/authorization.md` § "Blob-Level Authorization").
4. Write `scripts/check-spec-ids.sh`, wire it into `scripts/check-spec-links.sh`, and add `Spec:` annotations with ID lists to the three currently unannotated test modules (`claim_security.rs`, `blob_auth_security.rs`, `joiner_restart.rs`) so the check passes.
5. Write `specs/conformance-audit.md` and run the first audit once the IDs land; record its findings under `spdd/review/` (audit-only at this point).
6. Hard gate (planned, maintainer decision 2026-10-24): every audit finding is fixed as its own part — one finding per part, each with tests and its own SPDD classification — until the finding list is empty. Only then does `check-spec-ids.sh` flip the audited statement set from audit-only to hard-gate enforcement.
7. Full gate: `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `pnpm test:backend`, `pnpm lint`, `pnpm format:check`, `pnpm test:frontend`, `pnpm check:spec-links` (now both directions), `pnpm check:openapi:generated` (must stay green — no HTTP contract change).

## Verification

- `pnpm check:spec-links` fails when a spec ID lacks a bound test or a test cites a nonexistent ID (demonstrated by temporarily removing a binding in review, then restoring).
- Reading only `specs/authorization.md`, the entitlement lifecycle matrix answers: what happens when an exhausted entitlement is claimed, when it crosses a sweep-tick, and what survives a restart — without reading code.
- Reading only `specs/sync-reconciliation.md`, the share sync matrix answers: what a join, a restart, and a watcher event do in each of `joined` / `live-sync` / `resumed`.
- Each trust-boundary section states its validation contract and names the test module enforcing it.
- `specs/conformance-audit.md` checklist is executable by a person who did not write it (spot-checked in the first audit run).

## Risks

- **ID churn during early edits** — mitigated by the append-only rule and by `check-spec-ids.sh` rejecting duplicate IDs.
- **Prettier rewrites `.md` on commit** (`js-format` stage_fixed) — mitigated by re-reading spec files after their commit before exact-string patching.
- **The checker becomes a false-precision gate** if IDs are bound to weak tests — mitigated by naming the enforcing test module per matrix cell and per boundary in the spec itself, so a weak binding is visible on the page.
- **TB-DOC-KEY contract may exceed current enforcement** (no path-traversal validation found in `packages/backend/src/sync/apply.rs`) — the contract text is written to state required behavior; any gap found is recorded as a conformance finding rather than silently tolerated. Fixing enforcement is in scope as hard-gate parts (maintainer decision 2026-10-24), one finding per part.
- **Scope creep into doc rewriting** — only ID numbering, matrices, boundary sections, the audit doc and the checker are in scope; prose outside touched sections stays as is.

## Out of Scope

- Fixing code drift or enforcement gaps found by the first audit (they are logged as findings; fixes get their own stories).
- Numbering every declarative normative statement in one pass (the audit cadence expands coverage over time; the hard gate is the MUST/SHOULD set plus the sections this story touches).
- Frontend test-link strictness changes (`check-spec-links.sh --strict` remains opt-in).
- Changes to runtime behavior, HTTP contracts, or the event schema.

## Acceptance Criteria

- [x] Given `specs/authorization.md` and `specs/space-identity.md`, When inspected, Then every MUST/SHOULD statement (authorization.md lines 81, 83; space-identity.md lines 122–124) carries a stable `[PREFIX-NNN]` ID and a bound test module, and no ID is duplicated across `specs/*.md`.
- [x] Given `scripts/check-spec-ids.sh` (invoked from `scripts/check-spec-links.sh`), When a spec ID has no referencing `Spec:` annotation, Then `pnpm check:spec-links` exits non-zero and names the uncovered ID.
- [x] Given a `Spec:` annotation that cites an ID absent from `specs/*.md`, When `pnpm check:spec-links` runs, Then it exits non-zero and names the dangling ID and the test file.
- [x] Given `specs/authorization.md`, When the entitlement lifecycle matrix is read, Then it covers states `pending` / `claimed` / `exhausted` / `expired` / `revoked` × events `claim` / `sweep-tick` / `restart` / `grant-lookup`, every cell names the enforced effect and the proving test module, and exhaustion-vs-expiry semantics are stated unambiguously (exhaustion gates new claims only; expiry cascades to grant revocation).
- [x] Given `specs/sync-reconciliation.md`, When the share sync lifecycle matrix is read, Then it covers states `joined` / `live-sync` / `resumed` × events `join` / `restart` / `watcher-event`, every cell names the enforced effect and the proving test module (including `packages/backend/tests/joiner_restart.rs` for the restart column).
- [x] Given `specs/sync-reconciliation.md`, `specs/web-infrastructure.md` and `specs/authorization.md`, When read, Then each contains its trust-boundary section (TB-DOC-KEY, TB-WEB-PATH, TB-BLOB) with an explicit validation contract and the enforcing test module.
- [x] Given `packages/backend/tests/claim_security.rs`, `packages/backend/tests/blob_auth_security.rs` and `packages/backend/tests/joiner_restart.rs`, When inspected, Then each carries `Spec:` annotations with ID lists binding its tests to the statements they prove.
- [x] Given `specs/conformance-audit.md`, When read, Then it defines the cadence (quarterly at minimum, plus after protocol/authorization/sync changes) and a repeatable checklist whose first execution is recorded under `spdd/review/` with numbered `CONFORM-NNN` findings.
- [ ] Given the workspace, When the full gate runs (`cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `pnpm test:backend`, `pnpm lint`, `pnpm format:check`, `pnpm test:frontend`, `pnpm check:spec-links`, `pnpm check:openapi:generated`), Then all steps pass and no HTTP contract changed.
