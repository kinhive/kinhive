## 2026-10-25 — test(backend): pin three-peer re-share transitivity semantics (Story 70 AC 1–3)

- Scope: packages/backend/tests/three_peer_transitivity.rs (new)
- Why lightweight: Test-only additions pinning CURRENT transitivity semantics across three peers — no production code or spec change. Scenario code documents observed behavior: a Read joiner can mint a fresh Read invite for a joined share (issuance is not owner-gated), access obtained through a joiner is capped at Read everywhere, and revoking the middle peer is local to the revoking node (no cascade to second-generation grants).
- Risk check: `cargo fmt --all --check` and `cargo clippy --tests -- -D warnings` clean; the new `three_peer_transitivity` binary passes 3/3; neighboring suites (api_invites 5, api_tickets 16, e2e_backend_multi_app 5, joiner_restart 1) still green. Full `pnpm test:backend` skipped locally (scratch worktree below the 10 GiB free-disk guard).
- Follow-up: the observed rules are a spec gap — `specs/authorization.md` is silent on re-share transitivity; the owner decides whether to codify them with IDs (Story 70 migration step 6) or change the semantics first.
