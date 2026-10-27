# Analysis: FE API-response validation method (Story 78)

Status: Analysis (method selection for Story 78; no implementation yet)
Scope: `packages/web` only. Inputs: `requirements/[User-story-78]fe-api-response-validation.md`,
`packages/web/src/client/{api-rest,api-data,api-contracts}.mts`, `cache/mutationPolicies.mts`,
`generated/openapi.{json,d.ts}`, root `package.json`, `scripts/check-openapi-generated.sh`.
Honesty markers: [verified] = read in code at HEAD of `fix/hotpatch-health-check-401`;
[unverified] = claim about a third-party tool not checked in this run.

## 1. Where remote data actually enters the UI

- [verified] Exactly ONE browser `fetch` exists in the client: `request<T>()` in
  `src/client/api-rest.mts` (line 46). It handles 401 (`handleUnauthorized`) and `!res.ok`, then
  ends with `return res.json() as Promise<T>;` - an unchecked cast. This is the trust boundary.
  (The other `fetch` is in `src/server.mts`, the dev/prod proxy - out of scope.)
- [verified] All 26 methods of `apiRestClient` call `request<X>(...)` with a type argument taken
  from `api-contracts.mts`.
- [verified] Consumers never call `fetch` directly: reads go through `apiDataClient`
  (`api-data.mts`, `fetchCached` -> TanStack `apiQueryClient.fetchQuery`), writes through
  `cache/mutationPolicies.mts` (`execute: (variables) => apiRestClient.createShare(variables)` etc.).
  A rejection thrown in `request()` therefore already propagates as a normal query/mutation error
  to the existing UI error states - no consumer change needed for fail-closed.
- [verified] `api-contracts.mts` derives types from `components["schemas"]` of `openapi.d.ts`,
  with one hand-written fork: `Share` overrides `name | createdAt | rootPath` to
  required `string | null`, while `openapi.json` declares them OPTIONAL `["string","null"]`
  (`Share.required = ["id","capability"]`). Any validator must decide which is the truth; the spec
  must win (Story 78 "single source of truth"), so this override either moves into the backend
  schema (make the fields required) or the FE accepts `undefined`.
- [verified] `removeShare` uses `request<unknown>` and discards the body.
  `getShareSyncProgress` returns `SyncProgress | null` - the validator must allow `null` there.
- [verified] Spec facts: OpenAPI `3.1.0`, ~92 component schemas, nullability expressed as JSON
  Schema type arrays (`"type": ["string","null"]`), not 3.0 `nullable: true`. `zod ^4.4.3` is in
  `dependencies`, imported nowhere. CI already regenerates and diff-checks
  `openapi.json` + `openapi.d.ts` (`check:openapi:generated` in `test:ci`).

## 2. Options compared

| Axis                                               | 1 Hand zod                                        | 2 Generated from spec                           | 3 Structural guard             | 4 Typed-fetch wrapper         |
| -------------------------------------------------- | ------------------------------------------------- | ----------------------------------------------- | ------------------------------ | ----------------------------- |
| Drift vs spec                                      | High; needs conformance test                      | None by construction (CI regen check)           | High, silent                   | High, implicit                |
| Authoring cost                                     | ~26 response schemas + nested (~92 types) by hand | One generator script + config                   | Low per endpoint, grows ad hoc | Low, but per-call field lists |
| Enums/unions/nullables                             | Full                                              | Full (if tool handles 3.1 type arrays)          | Degrades fast                  | Partial                       |
| Error quality                                      | Good (zod issue paths)                            | Good (zod issue paths)                          | Whatever we write              | Whatever we write             |
| TS inference                                       | `z.infer` forks openapi.d.ts                      | `z.infer` should equal openapi.d.ts; assertable | none                           | none                          |
| zod dep                                            | used                                              | used                                            | drop                           | drop                          |
| Bundle                                             | zod runtime                                       | zod runtime + generated schemas                 | ~0                             | ~0                            |
| Meets AC 2/3 (missing, wrong type, null, bad enum) | yes                                               | yes                                             | only where coded               | only consumed fields          |

Notes:

- Options 3 and 4 fail Story 78's own acceptance criteria 2-3 in general form: they only reject
  what someone remembered to check; "unexpected enum value" and nested arrays (e.g.
  `SyncConflictRecord[]`, `ActivityEvent[]`) are exactly where hand-rolled guards under-check.
- Option 4 as described in the story is not really an alternative to 1/2 - the "one place"
  property is already given by `request()`. The real question is WHAT it checks against; the
  wrapper is the plug-in point for any option.
- Option 1 creates a second hand-written type source, which the story forbids without a
  conformance guard; with ~92 schemas that is permanent maintenance.

## 3. Recommendation: Option 2 (spec-generated zod schemas) wired via the existing `request()` boundary

Mechanism:

1. Generate `src/client/generated/openapi.zod.mts` from `generated/openapi.json` as a third step
   of root `generate:openapi`, so `check-openapi-generated.sh` diff-checks it like the other two
   artifacts (extend its hash list). Tool choice is an implementation detail with one hard
   requirement: correct OpenAPI 3.1 `type: [..., "null"]` handling and zod v4 output.
   Candidates [unverified for 3.1 + zod 4 support]: `@hey-api/openapi-ts` (zod plugin),
   `openapi-zod-client`, `orval`, or zod 4's own JSON-Schema import (`z.fromJSONSchema`,
   [unverified] availability/stability in 4.4) driven by a ~30-line script over
   `components.schemas`. Prefer whichever passes a spike against this spec with the
   Share/SyncProgress nullable cases.
2. Change the signature to `request(path, schema, options)` returning
   `Promise<z.infer<typeof schema>>`; replace `return res.json() as Promise<T>` with
   `parse(path, schema, await res.json())`. Each `apiRestClient` method passes its schema
   (e.g. `schemas.Share.array()`, `schemas.ShareSyncProgressResponse.nullable()`,
   `z.unknown()` for `removeShare`). Exactly one validation per response, consumers untouched
   (AC 4) - `ApiRestClient` interface keeps its types.
3. Fail closed: on `safeParse` failure throw `ApiValidationError { endpoint, issues (zod paths,
capped), excerpt (bounded, e.g. 500 chars) }` and `console.error` once. It flows through
   `fetchQuery`/mutation policies to the existing error UI. Also treat a JSON parse failure
   (proxy HTML page) as the same error type instead of a raw `SyntaxError`.
4. Conformance (AC 5, cheap since nothing is hand-written): a type-level test asserting
   `z.infer<schemas.X>` is mutually assignable to `components["schemas"]["X"]` for the
   response types used in `api-contracts.mts`. This also flushes out the `Share` override,
   which must be resolved in the backend spec, not in the FE.
5. zod stays (AC 6). Consider `zod/mini` if the bundle note shows a meaningful cost
   [unverified: size delta not measured here].

Trade-offs accepted:

- - No drift: schemas, `.d.ts` and backend share `openapi.json`; CI regen check already exists.
- - Full coverage of enums/unions/nulls/nested arrays; good error paths for debugging.
- - One more generator tool and generated file (~size comparable to `openapi.d.ts`, 52 KB
    source [unverified: minified/gz output]); zod runtime in the bundle; small parse cost per
    response (payloads here are small lists - negligible [unverified, not profiled]).
- - Strictness risk: a backend adding a new enum value breaks the FE until regenerated. That is
    the intended fail-closed behaviour, mitigated because FE and backend ship from one repo with
    the regen check in `test:ci`. Unknown extra object keys should be STRIPPED/allowed (zod default
    `object` strips), not rejected, to keep additive backend changes non-breaking.

Fail-closed vs fail-open: fail-closed recommended (story's stated gap; errors already have a UI
path through TanStack). Fail-open would reintroduce the exact "render anyway" failure the story
targets.

SPDD classification: `full` (new generated artifact, CI script change, client signature change,
spec statement). First step: a spike validating the generator against `openapi.json`.

## Resolution (Story 78 implementation)

- **FE `Share` override** — RESOLVED: the spec wins. The hand-wired override in
  `packages/web/src/client/api-contracts.mts` is deleted; `Share` is `Schemas["Share"]` and
  consumers treat `name`/`createdAt`/`rootPath` as `string | null | undefined`. The backend
  serializes those fields unconditionally (no `skip_serializing_if`), so the spec marks them
  optional only because `Option<T>` defaults to optional in utoipa; tightening the backend
  schema to `required` is a candidate for a later story and would follow automatically through
  the generated artifacts.
- **`getShareSyncProgress` `| null`** — the FE interface keeps `Promise<SyncProgress | null>`
  but the validator is strictly non-null (spec 200 shape `ShareSyncProgressResponse`): the
  implementation's non-null return satisfies the wider interface, the `| null` is UI-level
  initial state that never crosses the wire (the handler returns a full response or 404), and
  criterion 3 (reject `null` where non-null is required) stays intact.
- **Generator** — zod 4.4 does ship `z.fromJSONSchema`, but its output type is not statically
  inferred, so the artifact is emitted by `scripts/generate-openapi-zod.mjs` (deterministic,
  topologically ordered, fails loudly on unsupported JSON Schema keywords) and type identity
  with `openapi.d.ts` is enforced by a compile-time conformance assertion instead.
- **Bundle cost** — `main.js` 109.09 kB → 200.26 kB raw (31.75 kB → 57.32 kB gzip) with the zod
  runtime and the 56 generated schemas.
