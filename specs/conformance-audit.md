# Conformance Audit

> Living document — the repeatable spec-vs-code review for Kinhive's living
> specifications (`specs/*.md`). In the spirit of the external audit
> `kinhive-review-2026-10` (46 findings, several found purely by reading spec
> drift): the point is that reading the docs finds bugs. This file defines how we
> do that on a cadence instead of by accident.

## § When to Audit

- **At minimum quarterly.**
- **After any change to** `specs/`, `packages/backend/src/protocol/`, or the
  sync / authorization code paths (`packages/backend/src/sync/`,
  `packages/backend/src/services/`, `packages/backend/src/domain/ticket_policy.rs`,
  `packages/backend/src/auth/`).
- A change that updates a spec statement SHOULD record its `CONFORM-NNN` or a
  `Spec:` test binding in the same PR (Story 68's traceability goal).

## § The Checklist

Run these steps in order. Each step is executable by someone who did not write
the spec it inspects.

1. **ID coverage run.** Every normative statement (RFC-keyword `MUST`/`SHOULD`/
   `MUST NOT`, and declarative rules like "is denied only when", "fail closed")
   carries a stable ID (`PREFIX-NNN`). Report statements with no ID, IDs defined
   twice, IDs no test cites and test citations of IDs no spec defines. Tooling:
   `scripts/check-spec-ids.sh`, invoked at the end of
   `scripts/check-spec-links.sh` (`pnpm check:spec-links`): duplicate, uncited
   and dangling IDs already fail the check; unnumbered statements and shared
   prefixes stay report-only until Story 68 step 6 flips them to the hard gate
   (`--strict`).
2. **Lifecycle-matrix cell sampling.** For every state-machine matrix
   (`specs/ticket-lifecycle.md`, the Entitlement Lifecycle Matrix, the
   share-sync matrix), exercise **every `restart` column cell at least once** and
   one non-restart cell per row. A cell with no bound test is a finding.
3. **Trust-boundary walk.** For each trust boundary where remote data reaches
   disk or screen — TB-DOC-KEY (doc keys → filesystem paths), TB-WEB-PATH (web
   request paths → static files), TB-BLOB (blob requests → authorization) — read
   the stated contract and verify the code actually enforces it at the boundary
   named. A contract the code does not enforce is a finding (not "not wrong").
4. **Spec → code → test trace.** For N sampled IDs (N ≥ 5, spread across specs),
   follow: statement → the code path that claims to enforce it → the test that
   proves it. All three must name each other. A missing link at any hop is a
   finding.

## § Findings

- Numbered `CONFORM-NNN`, ordered oldest-first in the log below.
- Each finding states: the statement/section, what the code does, whether the
  spec is **silent**, **stale** (claims something the code does not do), or
  **unbound** (right but with no test), and the proposed resolution.
- Fix cadence (Story 68 step 6): one finding per part, each with its own tests
  and SPDD classification, until the list is empty.
- Archived under `spdd/review/` when closed.

## § Findings Log

<!-- Oldest first. Update in the audit that produces the finding. -->

### CONFORM-001 — `specs/authorization.md` is silent on joiner re-share

- **Section:** `§ Entitlement Claim Flow` / `§ Entitlement Security Properties`.
- **What the code does:** a peer holding a **Read** grant can issue a ticket /
  invite for the share to a third peer. `share_service::issue_ticket` has no
  ownership check on `/api/invites/create`, so a Read joiner mints a fresh invite
  and a third peer redeems it. The minted ticket is capped at the joiner's own
  capability (always Read), so the capability ceiling holds (see
  `packages/backend/tests/three_peer_transitivity.rs`
  `read_joiner_re_share_outcome_is_pinned`).
- **Status:** RESOLVED (2026-11-04, Story 79). Owner decision Q3 = A: the story
  states the W1 special case in place. `specs/authorization.md` § "Transitive
  Re-Share Write Forward" now codifies joiner re-share: AUTH-022 (a joiner grants
  a downstream edge, read or write, without an ownership check), AUTH-023 (an
  invite defaults to `Read`) and AUTH-029 (per-hop privacy). Bound tests:
  `packages/backend/tests/reshare_write_forward.rs`
  `read_joiner_offers_write_edge_without_reaching_the_owner`,
  `re_share_invite_defaults_to_a_read_edge`.

### CONFORM-002 — `specs/authorization.md` is silent on revocation cascade

- **Section:** `§ Peer Revocation` (and the Entitlement Lifecycle Matrix).
- **What the code does:** revoking a peer drops that peer's grants on the
  revoker only. A third peer's second-generation grant (obtained through the
  revoked peer) survives the sweep and every restart — revocation is
  local/independent, with **no cascade** across node boundaries (see
  `packages/backend/tests/three_peer_transitivity.rs`
  `revoking_the_middle_peer_does_not_cascade_to_third_peer`).
- **Status:** RESOLVED (2026-11-04, Story 79). Owner decision Q1 = R5 scope:
  re-shares are isolated by default, so an upstream revocation has nothing to
  cascade to. Cascade is confined to delegated-mint chains (P-CAP-13), which
  the tree does not implement yet, so nothing in it claims a cascade it cannot
  perform.
  AUTH-016 states it and AUTH-027 binds it. Bound tests:
  `packages/backend/tests/three_peer_transitivity.rs`
  `revoking_the_middle_peer_does_not_cascade_to_third_peer` and
  `packages/backend/tests/reshare_write_forward.rs`
  `revoking_the_upstream_peer_leaves_the_downstream_edge_active`.

### CONFORM-003 — `specs/authorization.md` replay-resistance row is stale on the rejoin cap

- **Section:** `§ Entitlement Security Properties` ("Replay resistance" row) —
  the Entitlement Lifecycle Matrix (`exhausted` × `claim`) points here.
- **What the code does:** a re-claim by the already bound node reports
  `use_count: 0` to the Cedar policy and does not consume use-count
  (`packages/backend/src/handlers/join_pipeline.rs` `validate_entitlement`,
  `packages/backend/src/protocol/entitlement_claim.rs` — both state that a
  re-claim by the bound node is idempotent), so the bound grantee rejoins at any
  `use_count`, including past `max_uses`. The cap only binds claims that would
  bind a new grantee.
- **Status:** STALE. The row says "Same nodeId can rejoin (within `max_uses`)",
  which the code does not enforce for the bound node.
- **Proposed resolution:** owner decision — either codify the idempotent rejoin
  ("the bound grantee's re-claim is idempotent and never consumes use-count;
  `max_uses` caps only claims binding a new grantee") and bind a test, or make
  the rejoin consume/cap `use_count` in code. Found by the first conformance
  audit (Story 68).
