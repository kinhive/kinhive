## 2026-11-05 — docs(auth): state that revocation keeps the live transport in open mode

- Scope: `specs/authorization.md` (new invariant AUTH-022, peer-revocation and ticket-revocation
  sections), `docs/10-deployment.md` (operator line), `docs/e2e-sync-flow-diagram.md` (revocation
  flow), `packages/backend/src/auth.rs` (documented no-op in open mode + registry docs),
  `packages/backend/tests/auth_hook.rs` (`open_mode_revocation_keeps_the_live_connection`,
  `strict_mode_revocation_closes_the_live_connection`), `packages/backend/tests/common/three_peer.rs`
  (`loopback_addr`), `packages/backend/tests/revocation_transport.rs`
  (`revoked_peer_in_open_mode_keeps_its_connection_and_new_fetch_is_denied`).
- Why lightweight: the story is a decision record, and the decision is already in the issue (option
  A, owner comment 2026-11-04). The deliverable is the invariant plus the tests that bind it; the
  only code change is one guard line making `AuthHook::disconnect_peer` a no-op in open mode, which
  is what the invariant requires. No new API, schema, event or wire variant.
- Risk check: the guard removes a close that open mode performed on every revocation path
  (`peer_service::revoke_peer`, `revoke_peer_share`, the cascade sweeps, ticket and entitlement
  revocation all call `disconnect_peer` unconditionally, and connections are tracked in both
  modes). Measured: with the guard removed the new `revocation_transport` test fails on
  "revoking a peer in open mode must not close its live connection", so the test is not vacuous and
  the previous behaviour is the one the spec now forbids. Strict mode keeps the close
  (`strict_mode_revocation_closes_the_live_connection`).
- Gates: `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `cargo nextest`
  (`auth_hook` 7/7, `revocation_transport` 1/1, full `pnpm test:backend`), `pnpm check:spec-links`,
  `prettier --check` on the edited markdown.
- Follow-up: doc-level metadata still replicates to a revoked peer after revocation — revocation
  cannot recall the namespace key obtained at join time — so the spec states that consequence
  instead of claiming the peer sees nothing new. Closing that gap is the separate
  metadata-scoping work, not this decision.
