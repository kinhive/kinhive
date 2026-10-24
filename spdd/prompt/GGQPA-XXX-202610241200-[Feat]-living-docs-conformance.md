# REASONS Canvas: Living Docs Conformance

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder.
- Story: `requirements/[User-story-68]living-docs-conformance.md`.
- Analysis: `spdd/analysis/GGQPA-XXX-202610241200-[Analysis]-living-docs-conformance.md`.
- Prior art: external audit `kinhive-review-2026-10` (46 findings; provenance comment at `specs/authorization.md:26`); stories 8, 41, 6, 9, 11.

## R — Requirements

### Goal

Every normative claim in `specs/*.md` is machine-checkable against at least one test, and the specs gain lifecycle matrices, trust-boundary contracts, and a conformance-audit cadence, so bugs are found by reading docs and diagrams alone.

### In Scope

- Stable normative statement IDs (`[PREFIX-NNN]`) on every MUST/SHOULD statement in `specs/*.md`, each bound to a test; append-only numbering; prefixes `AUTH-`/`SYNC-`/`TICKET-`/`WATCH-`/`SPACE-`/`ENDPOINT-`/`WEB-`/`UI-` mapped 1:1 to the eight spec files.
- `Spec:` annotation grammar extension: optional trailing ID list, e.g. `/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-001, AUTH-003]`.
- `scripts/check-spec-ids.sh` (new) + second phase wired into `scripts/check-spec-links.sh` so `pnpm check:spec-links` enforces: every spec ID has ≥1 referencing test, every referenced ID exists, no duplicate IDs.
- Entitlement lifecycle matrix in `specs/authorization.md`: `pending`/`claimed`/`exhausted`/`expired`/`revoked` × `claim`/`sweep-tick`/`restart`/`grant-lookup`; each cell = enforced effect + proving test module.
- Share sync lifecycle matrix in `specs/sync-reconciliation.md`: `joined`/`live-sync`/`resumed` × `join`/`restart`/`watcher-event`; same cell shape.
- Trust-boundary sections: TB-DOC-KEY (doc keys → filesystem paths) in `specs/sync-reconciliation.md`; TB-WEB-PATH (web request paths → static files) in `specs/web-infrastructure.md`; TB-BLOB (blob requests → authorization) as a contract restatement in `specs/authorization.md` § "Blob-Level Authorization".
- `specs/conformance-audit.md`: cadence (quarterly minimum; after any change to `specs/`, `packages/backend/src/protocol/`, sync/authorization paths) + repeatable checklist + `CONFORM-NNN` findings archived under `spdd/review/`.
- `Spec:` annotations with ID lists added to `packages/backend/tests/claim_security.rs`, `packages/backend/tests/blob_auth_security.rs`, `packages/backend/tests/joiner_restart.rs` (all zero-linked today).

### Out of Scope

- Fixing code drift or enforcement gaps the audit finds (each becomes its own story).
- Mass-numbering declarative statements in untouched spec sections (audit-driven expansion instead).
- Frontend link strictness changes; HTTP contract changes; any runtime behavior change.

### Acceptance Criteria

- [ ] Given `specs/authorization.md` lines 81/83 and `specs/space-identity.md` lines 122–124, When inspected, Then each MUST/SHOULD statement carries a unique `[PREFIX-NNN]` ID and names its bound test module.
- [ ] Given a spec ID with no referencing `Spec:` annotation, When `pnpm check:spec-links` runs, Then it exits non-zero naming the uncovered ID.
- [ ] Given a `Spec:` annotation citing a nonexistent ID, When `pnpm check:spec-links` runs, Then it exits non-zero naming the dangling ID and test file.
- [ ] Given the entitlement lifecycle matrix, When read, Then all 20 state×event cells name an enforced effect and a proving test module, and exhaustion-vs-expiry semantics are unambiguous (exhaustion gates new claims only; expiry cascades to grant revocation).
- [ ] Given the share sync lifecycle matrix, When read, Then all 9 state×event cells name an enforced effect and a proving test module, with the `restart` column proven by `packages/backend/tests/joiner_restart.rs` and § "Watcher Restoration on Startup".
- [ ] Given TB-DOC-KEY, TB-WEB-PATH, TB-BLOB sections, When read, Then each states its validation contract (checks, violation handling) and enforcing test module.
- [ ] Given the three previously unlinked test modules, When inspected, Then each carries `Spec:` annotations with ID lists.
- [ ] Given `specs/conformance-audit.md`, When read, Then the cadence and checklist are defined and the first audit run is recorded under `spdd/review/` with `CONFORM-NNN` findings.
- [ ] Given the workspace, When the full gate runs, Then all steps pass and `pnpm check:openapi:generated` stays green (no HTTP contract change).

### Non-functional Requirements

- Performance: `check-spec-ids.sh` is a grep/awk pass over ≤8 spec files and ≤40 test files — must add <2s to `pnpm check:spec-links`.
- Security: the docs change strengthens security reviewability (trust boundaries, deny-by-default blob auth, fail-closed grant lookup are stated where readers look); it changes no runtime behavior.
- Observability: audit findings (`CONFORM-NNN`) are the output channel; no new metrics/logs.

## E — Entities

```mermaid
classDiagram
    class NormativeStatement {
      +string Id  // [PREFIX-NNN], append-only
      +string SpecFile
      +string SectionHeading
      +string StatementText
      +string BoundTestModule
    }
    class SpecFile {
      +string Path  // specs/*.md
      +string Prefix  // AUTH, SYNC, ...
    }
    class LifecycleMatrix {
      +string Subsystem
      +string[] States
      +string[] Events  // includes "restart"
    }
    class MatrixCell {
      +string State
      +string Event
      +string EnforcedEffect
      +string ProvingTestModule
    }
    class TrustBoundary {
      +string Id  // TB-DOC-KEY, TB-WEB-PATH, TB-BLOB
      +string Source
      +string Sink
      +string ValidationContract
      +string ConformanceStatus
    }
    class ConformanceAuditRun {
      +date Date
      +string Scope
      +string[] Findings  // CONFORM-NNN
    }
    class TestBinding {
      +string TestModule
      +string[] StatementIds
    }
    SpecFile "1" --> "*" NormativeStatement
    LifecycleMatrix "1" --> "*" MatrixCell
    NormativeStatement "1" --> "*" TestBinding
    MatrixCell --> NormativeStatement
    TrustBoundary --> NormativeStatement
    ConformanceAuditRun --> TrustBoundary
```

- **NormativeStatement** — one MUST/SHOULD (later: declarative) claim in a spec. Invariant: ID unique, append-only, never detached from its statement. Owned by the spec file it lives in (`specs/*.md`).
- **SpecFile** — living doc with `## § …` sections; owns its ID prefix; 8 files today.
- **LifecycleMatrix / MatrixCell** — state × event truth table including the `restart` column; every cell names an effect and a test module. States of the entitlement matrix include derived `exhausted` (`use_count >= max_uses`; `TicketStatus` in `packages/backend/src/domain/ticket_policy.rs` has no such variant — the matrix must say so).
- **TrustBoundary** — untrusted-data contract: source (peer/remote), sink (disk/screen), validation rules, violation handling, enforcing test module, conformance status maintained by the audit.
- **TestBinding** — the `/// Spec: … [IDs]` annotation in a test module; the checker's edge between code and docs.
- **ConformanceAuditRun** — one execution of the `specs/conformance-audit.md` checklist; findings numbered `CONFORM-NNN`, archived under `spdd/review/`.

## A — Approach

### Chosen Strategy

Docs + tooling, no code change. (1) Number the five existing MUST/SHOULD statements and all statements in the sections this story touches; write the ID registry inline (one ID token at each statement end). (2) Reconcile the exhaustion-vs-expiry wording across `specs/authorization.md` § "Entitlement Claim Flow" step 5, § "Periodic Authorization Enforcement" step 1 and `specs/ticket-lifecycle.md` § "Ticket Statuses", then encode the settled semantics in the entitlement lifecycle matrix. (3) Add the share sync matrix, the three trust-boundary sections, and `specs/conformance-audit.md`. (4) Add `scripts/check-spec-ids.sh`, call it at the end of `scripts/check-spec-links.sh`, and annotate the three zero-linked test modules so CI passes with the gate active. Verification is docs-readable proof plus a green full gate with `check:openapi:generated` untouched.

### Rejected Alternatives

- **IDs + checker only** — leaves the ambiguity (class a) and silence (class c) bugs findable only in production; rejected as it fails the goal.
- **Fix code gaps in the same change** (e.g. doc-key traversal validation in `packages/backend/src/sync/apply.rs`) — mixes behavioral change into a docs-conformance review and breaks the "no runtime change" verification story; the gaps become `CONFORM-NNN` findings and their own stories.
- **Machine-readable spec format (YAML/JSON normative layer)** — heavy migration of 8 living docs and kills the prose readability that the debugging night proved valuable; the marker-in-markdown scheme keeps docs human-first.

### Migration / Rollout

Single change set; no data migration; no feature flags. Ordering inside the change: IDs first, then checker, then test annotations (so the checker is never red in a merged state). Rollback = revert the commit; the checker exits 0 on specs with zero IDs only in `--advisory` mode, which is dropped once numbering lands (advisory mode exists solely for the intermediate state during review of this very change).

## S — Structure

### Module / Package Layout

- `specs/` — living docs; each file owns one ID prefix.
- `scripts/` — gate scripts sourced/run from `package.json` `check:spec-links`.
- `packages/backend/tests/` — Rust integration tests carrying `/// Spec:` annotations.
- `packages/web/src/` — `server.mts` (TB-WEB-PATH subject) and `server.test.mts` (its tests).

### New Files

- `specs/conformance-audit.md` — audit cadence + repeatable checklist + findings format (`CONFORM-NNN`).
- `scripts/check-spec-ids.sh` — ID extraction + two-directional binding check + duplicate-ID check (+ `--selftest` golden cases).

### Modified Files

- `scripts/check-spec-links.sh` — invoke `check-spec-ids.sh` as a final phase; keep existing per-file link audit and `--strict` semantics.
- `specs/authorization.md` — ID markers; new `## § Entitlement Lifecycle Matrix`; exhaustion-vs-expiry wording reconciliation; TB-BLOB contract restatement in § "Blob-Level Authorization".
- `specs/sync-reconciliation.md` — ID markers; new `## § Share Sync Lifecycle Matrix`; new `## § Trust Boundary: Doc Keys to Filesystem Paths` (TB-DOC-KEY).
- `specs/space-identity.md` — ID markers on the three MUST NOT/MUST statements (lines 122–124).
- `specs/web-infrastructure.md` — new `### Trust Boundary: Request Paths to Static Files` (TB-WEB-PATH).
- `specs/ticket-lifecycle.md` — § "Ticket Statuses" `Claimed` row reworded to stop conflating ticket status with use exhaustion (keeps ID once assigned).
- `packages/backend/tests/claim_security.rs`, `packages/backend/tests/blob_auth_security.rs`, `packages/backend/tests/joiner_restart.rs` — `Spec:` annotations with ID lists (comments only).

### External Contracts

- `Spec:` annotation grammar: `/// Spec: specs/<file>.md § "<heading>" [ID, …]` — the ID list is optional and additive; existing annotations remain valid.
- `check-spec-ids.sh` CLI: `bash scripts/check-spec-ids.sh [--advisory] [--selftest]`; exit 0 clean / 1 violations.
- No HTTP, event-schema, or SQLite change.

## O — Operations

This change ships shell tooling and doc content; the operative artifacts are the checker script and the audit procedure.

- **`scripts/check-spec-ids.sh`** (new)
  - **Signature:** `check_spec_ids [--advisory] [--selftest]` (bash, `set -euo pipefail`, same style as `scripts/check-spec-links.sh`).
  - **Preconditions:** run from repo root (script self-locates like `check-spec-links.sh`); `specs/*.md` and `packages/backend/tests/*.rs` exist.
  - **Postconditions:** prints per-file ID counts and a violation list; exit 1 iff any hard violation.
  - **Checks:** (1) every `\[(?:[A-Z]+-\d{3})\]` marker in `specs/*.md` is unique per repo; (2) every spec ID is referenced by ≥1 `Spec:` annotation ID list across `packages/backend/tests/` and `packages/web/src/` (frontend references count as bindings; missing frontend bindings are warnings, matching `check-spec-links.sh`'s advisory frontend phase); (3) every referenced ID exists in `specs/*.md`; (4) every test file that carries IDs also carries the `§ "<heading>"` part (grammar completeness).
  - **Side effects:** none (pure read).
  - **Error modes:** unreadable spec file → exit 2 (distinct from violations); malformed marker (e.g. `[AUTH-1]`) → listed as violation.
- **`scripts/check-spec-links.sh`** (modified) — after the existing phases, runs `bash scripts/check-spec-ids.sh` (or `--advisory` when invoked with `--advisory`); propagates its exit code.
- **Conformance audit procedure** (`specs/conformance-audit.md`) — executed manually per cadence:
  1. Run `pnpm check:spec-links` (both phases) — record coverage counts.
  2. Walk each lifecycle matrix: verify every `restart` cell against the startup code path it names (§ "Whitelist and Trust Persistence", `rebuild_blob_share_index` in `packages/backend/src/services/share_service.rs`, § "Watcher Restoration on Startup").
  3. Walk each trust boundary: read the enforcing code (`packages/backend/src/sync/apply.rs`, `packages/web/src/server.mts` `resolveStaticFile`, `packages/backend/src/blob_auth.rs`) and tick the validation contract clause by clause.
  4. Sample ≥10 statement IDs; trace spec → enforcing code → test; any mismatch is a `CONFORM-NNN` finding.
  5. Write findings (numbered, each with class a/b/c per the story's bug taxonomy) into `spdd/review/conformance-audit-<YYYY-MM-DD>.md`.
- **Test-module binding map** (test functions fixed at implementation time inside these modules):
  - `claim_security.rs` — claim matrix column (`pending`/`claimed`/`exhausted`/`expired`/`revoked` × `claim`), concurrency cells.
  - `api_authorization.rs`, `entitlement_tests.rs`, `api_entitlements.rs` — Cedar evaluation step, revocation/expiry columns.
  - `projection_cache_tests.rs`, `ticket_store_tests.rs` — `restart` column (projection rebuild).
  - `joiner_restart.rs`, `e2e_sync.rs`, `join_pipeline_tests.rs` — share sync matrix, `restart`/`join` columns.
  - `notify_latency.rs`, `mirror_reconciliation.rs`, `auth_hook.rs`, `blob_auth_security.rs` — `watcher-event`/`sweep-tick` columns, TB-BLOB.
  - `packages/web/src/server.test.mts` — TB-WEB-PATH.

## N — Norms

- **Spec link grammar** — `/// Spec: specs/<section>.md § "<heading>"` (printed by `scripts/check-spec-links.sh` at failure); the ID list is a backward-compatible extension of this exact shape.
- **Living-doc convention** — specs "always reflect current behavior" (actual behavior, not aspirational) and are updated in the same PR that changes behavior (`specs/sync-reconciliation.md` header); the matrices and boundaries are living rows, not snapshots. (Sharpened 2026-10-24: "current", not "current expected".)
- **Story format** — `# User Story N: <Title>` H1 plus `## Status` with `State:`/`Readiness:` (enforced by `scripts/hooks/story-status-check.sh` and `scripts/generate-requirements-dashboard.sh`).
- **English-only artifacts** — all files above.
- **Error handling pattern (docs tooling)** — scripts follow `check-spec-links.sh` conventions: `set -euo pipefail`, ✓/✗ per item summary, actionable fix hint at failure.
- **Markdown formatting** — prettier (`js-format`, stage_fixed) rewrites staged `.md`; IDs are placed at statement ends so reflow cannot orphan them; re-read files after commit before exact-string patching.
- **SPDD trailer norms** — the implementation commit carries `SPDD: full` with `requirements/` staged; docs-only reconciliation later is `SPDD: lightweight` + waiver entry (per `docs/spdd-workflow-reference.md`).

## S — Safeguards

### Unit Tests

- `scripts/check-spec-ids.sh --selftest` — golden fixtures: duplicate ID, uncovered ID, dangling reference, malformed marker, valid annotated module (the script tests itself; no network/filesystem writes).

### Integration / Contract Tests

- `packages/backend/tests/claim_security.rs` — binds claim-column cells (expiry vs `max_uses` denial already exercised here).
- `packages/backend/tests/blob_auth_security.rs` — binds TB-BLOB deny-by-default and fail-closed cells.
- `packages/backend/tests/joiner_restart.rs` — binds the `restart` column of the share sync matrix (`joiner_restart_resumes_doc_sync`).
- `packages/backend/tests/api_authorization.rs` — binds § "Entitlement Claim Flow" IDs (already links this section).
- `packages/web/src/server.test.mts` — binds TB-WEB-PATH containment/404 behavior (`resolveStaticFile`).

### Static / Lint Rules

- `pnpm check:spec-links` = existing per-file link audit + new ID phase (hard gate in `pnpm test:ci`).
- Existing gates unchanged: `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `pnpm lint`, `pnpm format:check`, `pnpm check:openapi:generated` (green ⇒ no API drift).

### Observability

- Audit findings `CONFORM-NNN` in `spdd/review/conformance-audit-<date>.md`; checker output reports per-file ID counts so coverage decay is visible in CI logs.

### Rollback Plan

Revert the change set; `check-spec-ids.sh` in `--advisory` mode cannot block unrelated PRs during the transition window. No runtime state to migrate back.

## Consistency Findings

1. **`TicketStatus` vs "exhausted"** — `packages/backend/src/domain/ticket_policy.rs` defines `Pending | Claimed | Expired | Revoked` only; the story's state `exhausted` is derived (`use_count >= max_uses`), and `specs/ticket-lifecycle.md` § "Ticket Statuses" row `Claimed | All entitlement uses exhausted` conflates ticket status with use exhaustion. The matrix must state the derivation explicitly; the row gets reworded (ID preserved once assigned).
2. **Ambiguity is real in current prose** — `specs/authorization.md:85` (step 5) and `:156` (§ "Periodic Authorization Enforcement" step 1) both address exhaustion but with different framings; the class-(a) bug is reproduced by reading only these two lines plus `specs/ticket-lifecycle.md:73`.
3. **TB-DOC-KEY enforcement gap (expected `CONFORM` finding)** — `packages/backend/src/sync/apply.rs` (`apply_batch_with_fs`) joins a peer-derived `relative_path` (parsed from `file:` doc keys in `packages/backend/src/services/share_service.rs`) into `root_path` with no path-component validation found in `sync/`, `reconciler.rs`, or `share_service.rs`; `packages/backend/src/fs/validation.rs` validates only local root paths. The TB-DOC-KEY contract may describe behavior the code does not yet enforce — flagged, fixing it is out of scope for this story.
4. **Class-(b) drift is already patched in code** — `packages/backend/src/protocol/entitlement_claim.rs` today evaluates the Cedar policy ("Spec: Entitlement Claim Flow step 4 …"), so this story documents/binds the requirement rather than changing it; the drift lesson (an unbound correct spec found by production, not by tooling) is the motivation, not an open code item.
5. **Three test modules unbound** — `packages/backend/tests/claim_security.rs`, `blob_auth_security.rs`, `joiner_restart.rs` contain zero `Spec:` annotations; `scripts/check-spec-links.sh` flags every backend test file without one, so these must be annotated in the same change as the new gate or CI turns red.
6. **"No blob-level authorization section" vs repo state** — the debugging night found silence, but `specs/authorization.md` § "Blob-Level Authorization" exists today (provenance `kinhive-review-2026-10 SEC-005`, `specs/authorization.md:26`). Residual gap is not the section but its unnumbered/unbound statements and the missing validation-contract shape — which is what TB-BLOB delivers.
