# User Story 78: Runtime validation of FE API responses

## Status

State: Implemented
Readiness: Implemented — zod schemas are generated from `openapi.json` as a third generated artifact (`openapi.zod.mts`, single source of truth alongside `openapi.d.ts`) and every API response is validated at the FE API client boundary (fail closed with `ApiValidationError`: endpoint, zod issue paths capped at 10, body excerpt bounded to 500 chars); spec statements WEBCLIENT-001/002 in `specs/web-infrastructure.md` are bound to the tests. Verified: web build green, 164 web unit tests and 22 integration tests pass, lint and `format:check` clean, `pnpm check:openapi:generated` up to date. Bundle note: `main.js` 109.09 kB → 200.26 kB raw (31.75 kB → 57.32 kB gzip) with the zod runtime and the generated schemas.
SPDD classification: full (schema generation from the OpenAPI spec lands; trust-boundary change in `packages/web`).
Related: generated types `packages/web/src/client/generated/openapi.d.ts` (openapi-typescript),
Story 52 (event schema versioning — wire-shape discipline on the backend side), Story 8 /
Story 68 living docs (spec statements bound to tests).

## Story

As a Kinhive web user, I want the web app to check that an API response is actually shaped
the way the contract says before it renders it, so that a backend or proxy anomaly surfaces as a
clean, diagnosable validation error instead of a blank screen, a `TypeError` in the console, or a
silently wrong UI state.

## Problem

- **The FE trusts API responses blindly at runtime.**
  - `packages/web` validates responses ONLY with TypeScript types from the generated
    `packages/web/src/client/generated/openapi.d.ts` (openapi-typescript). That is
    compile-time erasure: the types vanish at build time and no value is ever checked on the wire.
  - Consequence: an unexpected or ill-shaped payload (missing field, wrong enum, null where a
    string is declared, a proxy error page parsed as JSON) passes every call site and fails
    later, deep in rendering — an unhandled exception or a half-rendered state instead of a
    validation error at the point where the bad data entered.
- **`zod` is a phantom dependency of `packages/web`.** It is declared in that package's
  dependencies but imported nowhere in the source. The tooling the team may believe is in place
  is not wired up at all.
- **No single trust boundary exists.** Remote data reaches UI code through the API client / fetch
  layer with nothing between the untrusted bytes and typed call sites, so each consumer would
  have to defend itself — and none does.

## Desired Outcome

- **A runtime trust boundary at the API client / fetch layer.** Every API response is validated
  once, at the point where remote data crosses into UI code, before any call site sees it.
  Validation is not scattered per component and not done twice (once in the client, again in
  consumers).
- **Fail closed on an invalid response.** A response that does not match the contract is a hard
  error: the call rejects with a structured validation error (endpoint, expected shape, a bounded
  excerpt of what arrived), the UI shows its existing error state, and the event is logged.
  No partial adoption of a bad payload, no silent fallback to defaults, no rendering anyway.
  (Fail-open — render best-effort and log — is a deliberate alternative; the owner's stated gap
  implies fail-closed, but the choice is recorded as an open point for the method analysis.)
- **The generated OpenAPI types stay the single source of truth.** Whatever mechanism is chosen
  must derive from the same OpenAPI spec / generated artifacts the TypeScript types come from, or
  be mechanically checked against them. Hand-written type forks that can drift from the spec are
  not acceptable.
- **The phantom `zod` dependency is resolved as a side effect** — either actually used by the
  chosen mechanism, or removed from `packages/web`'s dependencies.

## Options (method selection deferred)

Method selection requires a follow-up analysis; the owner explicitly deferred the choice. Candidate
mechanisms, stated neutrally:

1. **Hand-written zod schemas per endpoint.** Full control and precise error messages; but
   schemas duplicate the spec by hand and drift from the generated types unless a conformance
   test ties them together. Moderate ongoing cost.
2. **Schema generation from the OpenAPI spec** (e.g. generate zod/valibot schemas from the same
   spec openapi-typescript consumes). Single source of truth by construction, no drift; but adds
   a build-time tool, its output size, and one more generated artifact to keep honest in CI.
3. **A light structural guard** (hand-rolled shape checks, no schema library). Tiny runtime cost
   and zero dependencies; but weakest expressiveness (enums, unions, nested arrays degrade fast)
   and it is easy to under-check silently.
4. **A typed-fetch wrapper** (narrow runtime checks inside the client's request helper, focused on
   the fields each call site actually reads). Small and targeted; but validates only consumed
   fields, so unused-but-broken parts of a payload pass, and the check coverage is implicit.

Trade-off axes for the analysis: drift risk vs the generated types, bundle/runtime cost, error
quality for debugging, per-endpoint authoring cost, and test ergonomics.

## Migration Plan

1. **Follow-up analysis: pick the method** from the options above (or a stated alternative) and
   justify it against the trade-off axes; record the fail-closed vs fail-open decision and the
   shape of the structured validation error. This story cannot leave `Draft` before that exists.
2. **Wire the boundary.** Implement validation in the API client / fetch layer so every response
   crosses one check; consumers keep calling the same typed functions and see no signature change.
3. **Define the error surface.** One error type carrying endpoint, expected shape and a bounded
   payload excerpt; the UI's existing error state renders it; one log line per occurrence.
4. **Conformance guard.** Whatever is hand-written is mechanically compared to the generated
   types/spec (a test or a generated-vs-compiled check) so the two cannot drift unnoticed.
5. **Dependency hygiene.** Use `zod` for real or drop it from `packages/web`.
6. **Spec statement.** Normative statement with a stable ID in the API-contract living doc, bound
   to the tests below.

## Verification

- Unit tests on the client layer: a well-shaped response passes untouched; a missing field, a
  wrong-typed field, `null` where a string is declared, and an unexpected enum value each reject
  with the structured error (endpoint + expected shape present).
- A test proving coverage at the boundary: one check per response at the fetch layer, not per
  consumer (no call-site-level validation added).
- Conformance test (if a hand-written mechanism is chosen) fails when the generated types and the
  validation schema disagree.
- `pnpm test:frontend`, `pnpm lint`, `pnpm format:check`; bundle-size note if the choice adds
  a runtime schema library.

## Risks

- **Bundle and runtime cost** of a schema library on every response; the analysis must weigh it,
  and a large spec may push toward option 2 or 4.
- **Drift** if any hand-written schema is added without the conformance guard — the failure mode
  is a validation error on data that is actually valid.
- **False confidence**: a check validating only consumed fields (option 4) can let broken
  payloads through until some new call site reads them.
- **Error-surface misuse**: fail-closed turns a transient backend anomaly into a visible error;
  the UI must render the error state gracefully, never a crash.

## Out of Scope

- Validating requests going to the backend (outbound), and backend-side validation of its own
  outputs (the backend's contract is already the spec).
- WebSocket / event-stream payload validation (Story 52 territory).
- Fixing the backend when a response is invalid — this story is about detecting and surfacing,
  not repairing.
- UI redesign of error states (the existing error state is reused as-is).
- The choice of method itself (the follow-up analysis).

## Acceptance Criteria

1. [x] **Given** the API client returns a response matching the generated OpenAPI types
       **When** the call site consumes it
       **Then** the data passes through unchanged and no validation error is raised.

2. [x] **Given** a response missing a declared field, or carrying a wrong-typed field
       **When** it crosses the API client / fetch layer
       **Then** the call rejects with the structured validation error (endpoint and expected shape
       included), the UI shows its error state, and one log line is written.

3. [x] **Given** a response carrying `null` where the contract declares a string, or an unexpected
       enum value
       **When** it crosses the boundary
       **Then** it is rejected exactly like criterion 2 (fail closed — no partial adoption of the
       payload, no fallback defaults).

4. [x] **Given** any API call in the web app
       **When** it receives a response
       **Then** exactly one validation runs at the client / fetch layer, and call sites add no
       validation of their own.

5. [x] **Given** the chosen validation mechanism is hand-written
       **When** the generated OpenAPI types and the validation schema disagree
       **Then** the conformance test fails in CI. (Mechanism is generated; the compile-time
       conformance assertion in `packages/web/src/client/api-response-conformance.mts` covers the
       disagreement case regardless.)

6. [x] **Given** the resolved dependency state of `packages/web`
       **When** this story is done
       **Then** `zod` is either genuinely imported by the shipped validation code or removed from the
       package's dependencies.

7. [x] **Given** the implementation is merged
       **When** the living docs are checked
       **Then** the API-contract spec carries a normative statement with a stable ID naming the test
       that proves it.

8. [x] **Given** this story is still in `Draft`
       **When** the follow-up method analysis has not been written
       **Then** no implementation is started (the method choice is a hard prerequisite).
