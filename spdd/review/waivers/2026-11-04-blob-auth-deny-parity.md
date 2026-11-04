## 2026-11-04 — fix(blob-auth): equal work on both denial paths

- Scope: `packages/backend/src/blob_auth.rs` (`authorize_blob_access`, new `authorize_blob_batch`,
  the `GetManyRequestReceived` arm), `packages/backend/src/store/ticket_store.rs` (grant projection
  meter), `packages/backend/src/store/projection_cache.rs` (meter increment),
  `packages/backend/tests/blob_auth_security.rs` (`deny_paths_do_equal_work`,
  `get_many_examines_every_hash_before_denying`), `specs/authorization.md` (AUTH-021).
- Why lightweight: hardening fix for an information leak, not a feature. Story 292 names the defect,
  the two branches that differ in work and the design direction (one lookup each on the allowed path,
  every hash examined before a batch is answered), so there is no analysis to author: the policy
  outcome of every path is unchanged and the ordering inside the decision is what moves. No new
  protocol surface, no API, schema, event or wire-variant change.
- Risk check: the change is fail-closed in both directions. `DenyUnknownHash` now projects grants
  before returning, so a broken store turns a previously unknown-hash denial into `DenyStoreError` —
  a denied request either way, logged with its reason. A refused `get_many` batch now costs one grant
  projection per hash instead of one per request up to the first refusal; an allowed batch already
  paid that. The allowed path keeps one share-index read and one grant projection, so the swarm's
  cost is unchanged. Measured: `deny_paths_do_equal_work` (unknown hash 0 grant projections vs 1 for
  an ungranted hash before the fix; 1 vs 1 after, wall clock inside a 2x band) and
  `get_many_examines_every_hash_before_denying` (1 vs 3 projections for a three-hash batch with the
  refusal first before the fix; 3 vs 3 after). Both tests were re-run against the pre-fix shapes to
  prove they fail there.
- Gates: `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `cargo nextest`
  (`blob_auth_security` 11/11, `--lib` unit tests, full `pnpm test:backend`), `pnpm check:spec-links`,
  `pnpm build:web`.
- Follow-up: constant-time behaviour across the network is out of scope (scheduling and transport
  dominate); the cross-namespace metadata disclosure tracked as F1 is a separate defect.
