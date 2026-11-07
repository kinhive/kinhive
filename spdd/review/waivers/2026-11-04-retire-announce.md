## 2026-11-04 — chore(trust): retire the inert announce capability and protocols

- Scope: `packages/backend/src/domain/trust_reducer.rs` (`TrustCaps::can_announce_to`,
  `TrustState::can_announce_to_space`, `TrustState::has_space_grant`, the announce branch of
  `effective_caps` and the tests that only covered them),
  `packages/backend/src/protocol/content_announce.rs` and
  `packages/backend/src/protocol/trust_announce.rs` (both modules deleted),
  `packages/backend/src/protocol/mod.rs` and `packages/backend/src/lib.rs` (ALPN registration and
  module wiring), `packages/backend/src/services/share_service.rs` (the post-apply announce call),
  `packages/backend/src/services/trust_service.rs` (`build_announcement_for_peer`, the
  announcement wire types, the `canAnnounceTo` field on the two grant projections),
  `packages/backend/src/store/projection_cache.rs` (`list_trust_grants_to`, the trust-announce
  receiver's only reader), `packages/backend/src/handlers/{trust,peer_api,join_pipeline}.rs` (the
  API surface and the join-time default caps), `packages/web/src/client/components/*` (the third
  per-space toggle and its plumbing), the regenerated OpenAPI artifacts,
  `specs/authorization.md` (§ "Directional Trust Model", TRUST-001, TRUST-004),
  `specs/sync-reconciliation.md` (FETCH-003), and the backend/web tests that exercised the flag.
- Why lightweight: removal of an inert capability and two dead protocols, not a feature. The
  announce hint fired only after REMOTE content was applied and fed a provider registry that is
  repopulated from the manifest for every granted peer on every cycle, so it added no
  `(space, hash, peer)` pair the next cycle would not; its only observable effect was the
  `/api/contentProviders` statistics. `trust-announce` had no sender call site at all. No product
  behaviour changes: what a peer may fetch is still decided by `can_sync_from` through
  `content_discovery`, and `can_discover` still drives `GET /api/trust/discoverable`.
- Wire and storage compatibility: `TrustCaps` loses a field, so a `trust_state_cache` row written
  before this change carries an extra JSON key. `TrustCaps` deserializes with serde's default
  (unknown fields ignored), so those rows still load; `POST /api/trust/grant` likewise ignores a
  payload's `canAnnounceTo`, asserted by
  `api_trust::trust_grant_ignores_the_retired_announce_field`. Retiring an ALPN only removes an
  accept handler — no in-flight client depends on it, and a peer that still dials it gets
  `connection refused` on the stream, which the sender already treats as fire-and-forget.
- Gates: `cargo fmt --all --check`; `cargo clippy --tests -- -D warnings`;
  `cargo check --tests`; `pnpm test:backend`; `pnpm generate:openapi:zod` + `pnpm build:web`;
  `pnpm check:spec-links`; web unit tests.
- Follow-up: the offer/catalog flow this removes is re-specified separately as a pull (out of
  scope here, as are wildcard-grant retirement and bundle grants).
