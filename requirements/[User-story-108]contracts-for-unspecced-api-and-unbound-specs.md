# User Story 108: Contracts for Unspecced API Surface and Unbound Specs

## Status

State: Defined
Readiness: Ready. Found by the Night 3 conformance audit (F-05, F-08, F-09). Docs and tests only; no behavior change intended.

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

- [ ] Every OpenAPI route is either named in a spec contract or listed as OpenAPI-only.
- [ ] operator-auth, watcher-behavior and endpoint-runtime rules carry IDs cited by tests.
- [ ] `check-spec-ids.sh` reports zero uncited IDs.
