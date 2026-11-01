## 2026-10-31 — test(backend): three-peer scenarios cite spec lines, not stories (PR #122 review)

- Scope: packages/backend/tests/common/three_peer.rs, packages/backend/tests/three_peer_{churn,swarm,transitivity}.rs, spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Doc-comment and literal cleanup answering the owner's PR #122 review note "Don't refer to stories in the code". Drops the Story 70 / AC markers from the four test files and anchors each scenario to the statement it pins (AUTH-015–018 in `specs/authorization.md`, SYNC-002/004/005 in `specs/sync-reconciliation.md`), already added by this PR. Workspace-name literals `story70-*` become `three-peer-*`. No assertion, product code, API, schema or policy change.
- Risk check: `cargo fmt --all --check` clean; the only non-comment edits are the four workspace name literals passed to `create_share`, which no test asserts on.
- Follow-up: none.
