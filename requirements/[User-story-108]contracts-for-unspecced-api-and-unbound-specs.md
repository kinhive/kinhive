# User Story 108: Contracts for Unspecced API Surface and Unbound Specs

## Status

State: Implemented
Readiness: All three criteria implemented and verified (evidence per criterion below); closes to Done when the story's PR merges. The `[AUTH-014]` citations its gate depends on ship byte-identically to Story 106's and Story 107's PRs, so the three changes merge cleanly in any order.

## Story

As the owner, I want every shipped API route and every normative rule to have a short spec contract with an ID bound to a test, so that behavior that exists is reviewable from the specs alone.

## Problem

- 13 routes have no spec contract: `/api/trust/grant` (POST, DELETE), `/api/trust/grants`, `/api/trust/discoverable`, `/api/conflicts/resolve-all`, `/api/invites/list`, `/api/shareCreate`, `/api/shareRemove`, `/api/validatePath`, `/api/tickets/issued`, `/api/tickets/joined`, `/api/activity`, `/api/mounts`.
- Self-join rejection (`services/invite_service.rs`) is enforced and tested, but it has no spec heading.
- Multi-source download with trust filtering is shipped (`tests/multi_source_download.rs`), but the spec had only a "Future" paragraph.
- `specs/operator-auth.md` and `specs/watcher-behavior.md` carry zero statement IDs, and the endpoint-runtime bind/key rules are unbound; `check-spec-ids.sh` misses plain declarative rules.

## Design

1. Contract sections (minimal: request → effect → error codes) for the trust API, `conflicts/resolve-all`, self-join rejection and multi-source download, each with an ID and a citing test.
2. IDs for the operator-auth rules (constant-time compare, 401 + `WWW-Authenticate`, loopback default) and the watcher/endpoint-runtime rules; bind the existing tests.
3. Routes that are pure listings (`tickets/issued`, `activity`, `mounts`) are covered by OpenAPI. Name them in the coverage list rather than writing prose.

## Acceptance Criteria

- [x] Every OpenAPI route is either named in a spec contract or listed as OpenAPI-only. — `specs/api-surface.md` § "Route Coverage" lists all 33 operations of the 32 OpenAPI paths, generated from `packages/web/src/client/generated/openapi.json`: the pure listings (`tickets/issued`, `tickets/joined`, `invites/list`, `activity`, `mounts`) and the schema route itself are marked OpenAPI-only, and every other row names its contract section. The 13 F-05 routes land as: trust API → § "Trust API Contract" (TRUST-001..004), `conflicts/resolve-all` → § "Bulk Conflict Resolution" (CONF-001), `shareCreate`/`shareRemove`/`validatePath` named in `specs/space-identity.md`, listings → OpenAPI-only.
- [x] operator-auth, watcher-behavior and endpoint-runtime rules carry IDs cited by tests. — OPAUTH-001..007 (`specs/operator-auth.md`), WATCH-004..007 (`specs/watcher-behavior.md`), IROH-001..004 (`specs/endpoint-runtime.md`); every ID names its enforcing test and the citing `Spec:` line carries the ID. Contract IDs: TRUST-001..004, CONF-001, JOIN-001 (`specs/authorization.md`), FETCH-001..003 (`specs/sync-reconciliation.md`), each bound to an existing test except TRUST-004, whose endpoint test (`api_trust.rs::discoverable_lists_inbound_can_discover_grants`) is added here. Untested halves of the named rules read UNBOUND in place (token rotation path, re-join exemption, remote self-join path, bind-port startup failure, poll-fallback readiness, resolve-all empty case).
- [x] `check-spec-ids.sh` reports zero uncited IDs. — 91 IDs defined, 91 cited by tests, 0 findings (baseline before this story: 67 IDs, AUTH-014 uncited).
