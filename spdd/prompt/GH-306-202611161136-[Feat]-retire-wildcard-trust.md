# Prompt: Retire the wildcard trust grant

## Context

Read `spdd/analysis/GH-306-202611161136-[Analysis]-retire-wildcard-trust.md` first. It records the
settled forks: the wildcard is deleted rather than converted, the refusal sits at the API ingress
and again in the reducer, `effective_caps` becomes an exact-Space lookup, a cached `"*"` is pruned
at replay, and the use cases move to the bundle story (GH-307) and the catalog (GH-308).

Story: GH-306. The branch is cut from `main` @ `d95bb33`.

## What to build

1. **`packages/backend/src/domain/trust_reducer.rs`** — delete `WILDCARD_SPACE` and
   `has_wildcard_trust`; add `pub fn is_wildcard_space(space_id: &str) -> bool` (`"*"`);
   `effective_caps` returns `grants.get(space_id).cloned()` or `TrustCaps::none()`, and
   `TrustCaps::none()` for the wildcard key itself; `TrustReducer::reduce` gets guard arms that
   ignore `SpaceTrustGranted` and `SpaceTrustUpdated` carrying `"*"` (no state change, no effect).

2. **`packages/backend/src/handlers/trust.rs`** — `trust_grant` answers `400` when `spaceId` is
   `"*"`, after the existing empty-field checks.

3. **`packages/backend/src/store/projection_cache/replay.rs`** — `replay_trust_stream` prunes
   `"*"` from a state loaded out of a snapshot, so a stream past `snapshot_threshold` cannot serve
   the retired row until its next event.

4. **`packages/backend/tests/reducer_tests.rs`** — replace the wildcard-union tests in
   `trust_state_tests` with exact-Space and refusal assertions: exact resolution, no widening from
   a `"*"` key beside a real grant, `effective_caps("*")` empty, both grant-shaped events ignored,
   and a wildcard event leaving an existing grant untouched.

5. **`packages/backend/tests/api_trust.rs`** — `trust_grant_rejects_wildcard_space` (400 with a
   body naming the rule, no row recorded, the same request for one Space answers 200) and
   `discoverable_never_lists_a_wildcard_grant` (a legacy `"*"` event emitted directly is dropped
   while the per-Space grant beside it lists).

6. **`specs/authorization.md`** — remove § "Wildcard Trust" entirely; state the exact-Space rule in
   § "Per-Space Independence" and name the two replacement mechanisms (GH-307 bundle, GH-308
   catalog); rewrite TRUST-005 as met with its bound tests and drop the `**Not met:**` clause;
   correct the "Manual trust" bullet, which promised auto-trust on future Spaces.

7. **`spdd/analysis/GH-306-202611161136-[Analysis]-retire-wildcard-trust.md`** and this file are
   the staged SPDD artifacts for the commit.

## Verification

`cargo nextest run --test-threads 2 -E 'not test(stalled_sync_round_does_not_wedge_a_joined_space)'`
under the build lock, plus the four checks in the story's `## Verification`:

1. `git grep -n 'WILDCARD_SPACE' -- packages/backend/src` → no hits.
2. the trust tests above are green (exact-Space assertions only).
3. live API: `spaceId: "*"` → `400`, a real Space → `200`, `GET /api/trust/discoverable` lists no
   `"*"`.
4. `git grep -n -i 'wildcard trust\|applies to all spaces' -- specs docs` → no hit claiming a
   capability, and both replacement mechanisms are named in `specs/`.
