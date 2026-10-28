# Analysis: Living Docs Conformance

## Business Input

From the production debugging night (story 92, "Living docs conformance"):

> Make the living docs close enough to truth that bugs can be found by reading docs and diagrams alone.

The night found bugs in three classes:

- **(a) Ambiguous spec text** — use-count exhaustion vs expiry semantics in `specs/authorization.md`.
- **(b) Code drift from a correct spec** — the remote entitlement-claim ALPN never evaluated Cedar though `specs/authorization.md` § "Entitlement Claim Flow" step 4 required it.
- **(c) Spec silence** — no restart/recovery lifecycle section, no bound blob-level authorization rules, no trust-boundary contracts for peer-supplied doc keys.

Required deliverables (from the business request):

1. Normative statement IDs (e.g. `AUTH-001`) for every MUST/SHOULD statement in `specs/*.md`, each with a bound test name; `scripts/check-spec-links.sh` (or a new script) verifies every normative ID has at least one referencing test and fails CI otherwise.
2. Lifecycle matrices per subsystem (state × event tables with a `restart` column): entitlement lifecycle (`pending`/`claimed`/`exhausted`/`expired`/`revoked` × `claim`/`sweep-tick`/`restart`/`grant-lookup`) and share sync lifecycle (`joined`/`live-sync`/`resumed` × `join`/`restart`/`watcher-event`); each cell names the enforced effect and the proving test.
3. Trust-boundary sections wherever peer/remote data reaches disk or screen (doc keys → filesystem paths, web request paths → static files, blob requests → authorization), each stating the validation contract.
4. A conformance-audit cadence: periodic spec-vs-code review (as the external audit `kinhive-review-2026-10` did — 46 findings, several by reading spec drift), defined as a repeatable checklist.

**Goal (one sentence):** Every normative claim in `specs/*.md` becomes machine-checkable against at least one test, and the docs gain the matrices, boundary contracts, and audit cadence that make drift and silence visible by reading alone.

**In scope:** `specs/*.md` content (IDs, matrices, boundary sections), `scripts/check-spec-links.sh` + new `scripts/check-spec-ids.sh`, `Spec:` annotation grammar extension, `specs/conformance-audit.md`, `Spec:` annotations in the three currently unannotated test modules.

**Out of scope:** Fixing code drift/enforcement gaps found by the audit; mass-numbering of declarative statements in untouched sections; HTTP contract changes; runtime behavior changes.

**Constraints:** English-only artifacts; `pnpm check:openapi:generated` must stay green; prettier rewrites staged `.md` on commit; `requirements/README.md` is generated, never hand-edited.

**Linked work items:** No GitHub issue — GGQPA-XXX placeholder.

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder (per house convention for unissued work).
- Prior art: `kinhive-review-2026-10` external audit (46 findings; provenance comment `<!-- Informed by: kinhive-review-2026-10 SEC-005 -->` at `specs/authorization.md:26`).
- Stories: 8 (living specification documents), 41 (advisory SPDD lint), 6 (continuous authorization enforcement), 9 (smart entitlement expiry enforcement), 11 (watcher initial-scan gate).

## Project Fingerprint

- **Stack:** Rust (axum) backend in `packages/backend/` with Iroh P2P (`iroh`, `iroh-blobs`, `iroh-docs`, `iroh-gossip`) and SQLite event sourcing; Node/TypeScript web UI in `packages/web/` (Express proxy in `packages/web/src/server.mts`); pnpm workspace + turbo.
- **Entry points:** `packages/backend/src/main.rs` / `lib.rs` (axum router, `build_endpoint`), `packages/web/src/server.mts` (static + `/api/*` proxy), `packages/backend/src/bin/` helpers.
- **Testing conventions:** Backend integration tests in `packages/backend/tests/*.rs` with `common/support.rs` helpers; `/// Spec: specs/<file>.md § "<heading>"` doc links above `#[test]`; frontend vitest tests under `packages/web/src/**.test.mts`. Gate commands: `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `pnpm test:backend`, `pnpm lint`, `pnpm format:check`, `pnpm test:frontend`, `pnpm check:spec-links`, `pnpm check:openapi:generated` (see `package.json` `test:ci`).
- **Living docs:** `specs/` — `authorization.md`, `endpoint-runtime.md`, `space-identity.md`, `sync-reconciliation.md`, `ticket-lifecycle.md`, `ui-components.md`, `watcher-behavior.md`, `web-infrastructure.md`; maintained as "always reflects current behavior", updated in the same PR that changes behavior.
- **SPDD tooling:** `scripts/check-spec-links.sh`, `scripts/generate-requirements-dashboard.sh`, `scripts/hooks/` (`story-status-check.sh`, `advisory-spdd-lint.sh`), `scripts/spdd-common.sh`, lefthook gates.

## Relevant Codebase Surface

- `scripts/check-spec-links.sh` — today's one-directional check: every backend test file must contain ≥1 `Spec:` annotation (frontend advisory unless `--strict`); the target annotation grammar is printed at failure: `/// Spec: specs/<section>.md § "<heading>"`.
- `specs/authorization.md` — the class-(a) and class-(b) site: § "Entitlement Claim Flow" (steps 1–6, incl. step 4 "The entitlement's Cedar policy is evaluated"), § "Entitlement Security Properties", § "Periodic Authorization Enforcement" (step 1: "Use-count exhaustion is not expiry: it gates new claims only and never cascades into grant revocation"), § "Blob-Level Authorization", § "Whitelist and Trust Persistence" (startup rebuild), § "Sync-Loop Pre-Cycle Authorization Check".
- `specs/ticket-lifecycle.md` — § "Ticket Statuses" (row `Claimed | All entitlement uses exhausted`), § "Entitlement Creation/Revocation/Listing", § "Ticket Constraint System" (`max_uses` defaults to 1).
- `specs/sync-reconciliation.md` — § "Read-Only Mirror Sync Lifecycle" (phases `discovering-local-state` → `fetching-manifest` → `applying-plan` → `completed` | `error`), § "Bidirectional Sync" (watcher-first initial-scan gate), § "Watcher Restoration on Startup", § "Reconciliation (LWW)".
- `specs/web-infrastructure.md` — § "Express Proxy Server" → § "Static Assets", § "API Proxy", § "Unknown Routes".
- `specs/space-identity.md` — § "Root Path Validation", § "Local Mirror File Conflict Rule" (the three MUST NOT/MUST statements, lines 122–124).
- `packages/backend/src/protocol/entitlement_claim.rs` — remote claim ALPN (`ENTITLEMENT_CLAIM_ALPN = b"/kinhive/entitlement-claim/1"`); today evaluates Cedar with the comment "Spec: Entitlement Claim Flow step 4 — the remote path enforces the same Cedar policy as the local join path"; idempotent re-claim by the bound node must not consume use-count; denies: "ticket not issued by this node", "ticket unavailable", "entitlement does not belong to this ticket", "entitlement bound to a different node", "entitlement policy denied", "grant lookup failed" (fail closed).
- `packages/backend/src/handlers/join_pipeline.rs` — local join path: "Step 1: Local ticket lookup + Cedar policy" (`evaluate_join`), re-join reports `use_count: 0` "so the Cedar policy doesn't block the rejoin".
- `packages/backend/src/domain/ticket_policy.rs` — `TicketStatus` enum: `Pending`, `Claimed`, `Expired`, `Revoked` (no `Exhausted` variant — exhaustion is derived from `use_count`/`max_uses`).
- `packages/backend/src/domain/ticket_reducer.rs` — `TicketEvent::{EntitlementCreated, EntitlementClaimed, EntitlementRevoked, …}`.
- `packages/backend/src/services/share_service.rs` — `rebuild_blob_share_index` ("Runs at startup before the router accepts connections… Any read failure aborts startup"), `fetch_meta_sizes` (`meta:file:` key prefix), manifest building from `file:` keys (`key[5..]` → `relative_path`).
- `packages/backend/src/sync/apply.rs` — `apply_batch_with_fs` joins peer-derived `relative_path` into `root_path` (`root_path.join(&relative_path)`) for Create/Update/Rename/Delete; no path-component validation found in this module (TB-DOC-KEY gap candidate).
- `packages/backend/src/blob_auth.rs` — `BlobShareIndex` (deny-by-default per-hash blob authorization).
- `packages/backend/src/fs/validation.rs` — `validate_root_path`, `MountDescriptor` (local root-path trust, not peer-supplied keys).
- `packages/web/src/server.mts` — `resolveStaticFile`: URL decode, `path.resolve` containment under `public/`, realpath canonical-prefix check, else 404 (`res.writeHead(404)`).
- Test modules (binding targets): `packages/backend/tests/claim_security.rs` (`foreign_claim_after_expiry_is_denied`, `foreign_claim_beyond_max_uses_is_denied`, `concurrent_claims_grant_exactly_one_node`, `racing_claims_on_one_handler_bind_exactly_one_node` — 0 `Spec:` links today), `packages/backend/tests/blob_auth_security.rs` (0 links), `packages/backend/tests/joiner_restart.rs` (`joiner_restart_resumes_doc_sync` — 0 links), `packages/backend/tests/api_authorization.rs` (already links § "Entitlement Claim Flow", § "Entitlement Security Properties"), `packages/backend/tests/entitlement_tests.rs`, `packages/backend/tests/api_entitlements.rs`, `packages/backend/tests/projection_cache_tests.rs`, `packages/backend/tests/ticket_store_tests.rs`, `packages/backend/tests/mirror_reconciliation.rs`, `packages/backend/tests/e2e_sync.rs`, `packages/backend/tests/join_pipeline_tests.rs`, `packages/backend/tests/notify_latency.rs`, `packages/web/src/server.test.mts`.
- `package.json` — `check:spec-links` → `bash scripts/check-spec-links.sh`; `test:ci` chains `check:openapi:generated`, `check:spec-links`, web unit/integration, e2e.

## Domain Concepts

### Reuse

- **`Spec:` annotation** (`scripts/check-spec-links.sh` failure hint) — the existing test↔spec link grammar; extended with an optional trailing ID list, never replaced.
- **Living spec section headings** (`## § …` in `specs/*.md`) — IDs attach to statements inside existing sections; sections are not renamed.
- **Event-sourced entitlement state** (`TicketEvent` + projections) — the lifecycle matrix documents this, it does not change it.
- **`BlobShareIndex`** and its startup rebuild (`rebuild_blob_share_index`) — already the enforcement point for TB-BLOB; the spec only needs to state its contract.

### Extend

- **`scripts/check-spec-links.sh`** — gains a second phase (ID coverage) via a new helper, keeping one CI entry point (`pnpm check:spec-links`).
- **`specs/authorization.md`** — ID markers, entitlement lifecycle matrix, TB-BLOB contract restatement inside § "Blob-Level Authorization"; wording fix reconciling § "Entitlement Claim Flow" step 5, § "Periodic Authorization Enforcement" step 1, and `specs/ticket-lifecycle.md` § "Ticket Statuses".
- **`specs/sync-reconciliation.md`** — share sync lifecycle matrix, TB-DOC-KEY section, restart semantics unified with § "Watcher Restoration on Startup".
- **`specs/web-infrastructure.md`** — TB-WEB-PATH section stating the contract `packages/web/src/server.mts` already implements.

### Introduce

- **Normative statement ID** (`[PREFIX-NNN]`) — new concept, justified: no existing artifact can name a single sentence of a spec, which is exactly what both the checker and the audit need. ID prefixes map 1:1 to spec files (table in Desired Outcome).
- **Trust boundary (TB-\*) contract** — a spec-level paragraph with a fixed shape: source of untrusted data, sink, validation rules, violation handling, enforcing test module. New because existing sections describe flows but never the validation contract of the boundary.
- **Conformance audit (`CONFORM-NNN` findings, `specs/conformance-audit.md`)** — new procedural concept; the external audit's format is the model.

### Business Rules

- IDs are append-only: never reused, never renumbered; a reworded statement keeps its ID.
- Every MUST/SHOULD statement carries exactly one ID and at least one bound test (module named in the spec; test function fixed at implementation).
- Exhaustion ≠ expiry: `use_count >= max_uses` denies new claims only; expiry additionally cascades to grant revocation (§ "Periodic Authorization Enforcement" step 1 is the authoritative wording; the matrix and `specs/ticket-lifecycle.md` must agree).
- Fail-closed on grant lookup (both ALPN paths in `entitlement_claim.rs`).
- A restart never consumes entitlement use-count and never loses projected entitlement/peer state (event replay + `rebuild_blob_share_index` before the router accepts connections).
- Peer-supplied doc-key paths must stay inside the share root; violations become conflicts, never writes (contract text; enforcement gap recorded, not assumed).

## Strategic Approach

### Candidates

1. **IDs + checker only** (S) — number statements, add `check-spec-ids.sh`, skip matrices/boundaries/audit. Cheap, but leaves classes (a) and (c) unaddressed; the night's bugs would still be invisible to a reader.
2. **Full deliverable set, docs + checker, no code fixes** (M) — IDs, matrices, trust-boundary sections, audit cadence, one new script + one script extension; enforcement gaps the docs surface are logged as findings. Covers all three bug classes at the documentation/tooling layer without touching runtime behavior.
3. **Deliverable set + code enforcement fixes** (L) — as 2, plus fixing every drift/gap (e.g. doc-key traversal validation in `sync/apply.rs`). Highest value per bug but mixes doc conformance with behavioral change, bloating review and invalidating "no HTTP/runtime change" verification.

### Recommendation

**Candidate 3 — decided by the maintainer (2026-10-24 review):** deliverables plus code
enforcement fixes, executed in parts. The audit runs first (findings only), then a
planned hard gate fixes everything the audit finds, in sequenced parts.

### Rationale

The story's goal is that bugs are findable by reading; the deliverables are documentation and one gate script. Class (b) (Cedar drift) shows the cost of _unbound_ correct specs; class (a) shows the cost of ambiguous prose; class (c) shows the cost of silence. Candidate 3 fixes all three at the documentation/tooling layer AND closes the enforcement gaps they surface. Sequencing keeps review manageable: part 1 is docs + checker + audit-only; each hard-gate part then fixes one audit finding with its own tests, so behavioral changes stay reviewable per part instead of one mixed pass.

## Risks & Gaps

### Technical Risks

- **ID stability under prettier reformatting** — `js-format` stage_fixed rewrites staged `.md`; IDs must be placed so formatting cannot merge/split them from their statement (one ID token at statement end, blank lines respected). Mitigation: `check-spec-ids.sh` parses line-based markers, re-verified after any format pass.
- **Checker false negatives from loose parsing** — annotation grammar must match real `/// Spec:` lines (e.g. `packages/backend/tests/api_authorization.rs:14`). Mitigation: extract via the same regex the checker prints as its fix hint; golden test in the script's own `--selftest`.
- **Scope of "every MUST/SHOULD" vs declarative statements** — only 5 literal RFC-keyword statements exist today (`specs/authorization.md:81,83`; `specs/space-identity.md:122–124`); most normative claims are declarative. Mitigation: hard gate on the 5 + all statements in touched sections; the audit expands coverage — explicitly stated in the story's Out of Scope.

### Product Risks

- **Docs claiming contracts the code does not enforce** (TB-DOC-KEY) — a reader would trust the doc and be wrong. Mitigation: each trust-boundary section carries a "conformance status" line the audit maintains; gaps are findings, and the story says so in its Risks table.
- **Over-strict CI blocking unrelated PRs** — a new failing check on existing unannotated modules. Mitigation: land the annotations (`claim_security.rs`, `blob_auth_security.rs`, `joiner_restart.rs`) in the same change as the checker.

### Knowledge Gaps

- Whether any code outside `sync/apply.rs` sanitizes `relative_path` before filesystem use (search of `sync/`, `reconciler.rs`, `share_service.rs` found none; `fs/validation.rs` covers only local root paths). Flagged as an expected audit finding, not assumed either way in the checker.
- Whether frontend `Spec:` annotations should be part of the hard ID gate (today frontend links are advisory). Decision deferred to implementation default: IDs referenced from `packages/web/src/**.test.*` count as bindings, but missing frontend bindings do not fail CI (consistent with `--strict` opt-in).

### Open Questions

1. Should declarative normative statements in _untouched_ sections be required by `check-spec-ids.sh` from day one, or only by the audit cadence? **Decided (2026-10-24):** audit-only at first — and a hard gate is planned: everything the audit finds gets fixed, in parts. The gate tightens as the parts land.
2. Does the conformance audit run as a documented manual cadence only, or also as a scheduled CI advisory job? (Proposed: manual cadence first; a scheduled advisory can be a later story.)
3. Placement of the entitlement lifecycle matrix: inside `specs/authorization.md` § "Entitlement Model" or its own `## § Entitlement Lifecycle Matrix` section? **Decided (2026-10-24):** its own section, as proposed — matrices are referenced by ID and by the audit checklist.

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen
- [ ] Open questions resolved or explicitly deferred (deferred with proposals above; harmless to the Canvas shape)
