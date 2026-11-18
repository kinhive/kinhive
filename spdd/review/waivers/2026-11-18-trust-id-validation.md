## 2026-11-18 — fix(trust): reject delimiter, whitespace, and control chars in trust IDs

- Scope: `packages/backend/src/services/trust_service.rs` (reject `:`, whitespace, and control
  characters in `validate_grantee` and `validate_space_id` while preserving synthetic non-hex IDs
  and the `"*"` wildcard error contract; add `validate_bundle_id` rejecting whitespace/control chars
  while still allowing `:` for `"new-space:<space_id>"` bundles; validate `space_id` in
  `grant_new_space_defaults`; skip malformed cache keys in `list_discoverable`; add unit tests).
- Why lightweight: Targeted input-validation bugfix preventing composite trust stream key delimiter
  collisions (`trust:{granter}:{grantee}`) and malformed identifiers. No new domain entities,
  persistence schema changes, or cross-module architectural changes are introduced, and existing
  API contracts (including synthetic non-hex IDs and `"new-space:<space_id>"` bundle IDs) remain
  unchanged.
- Risk check: `cargo fmt --all --check` (0), `cargo clippy --workspace --tests -- -D warnings` (0),
  `cargo nextest run --workspace --lib` (303/303 passed, including 9 new `trust_service::tests`),
  `cargo nextest run --test api_trust` (16/16 passed), `cargo nextest run --test api_grants` (23/23
  passed), `pnpm format:check` (0), and `bash scripts/hooks/secret-guard.sh --staged` (0).
- Follow-up: None.
