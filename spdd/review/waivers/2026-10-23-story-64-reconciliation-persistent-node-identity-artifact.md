## 2026-10-23 — Story 64 reconciliation (persistent node identity artifact alignment)

- Scope: requirements/[User-story-64]persistent-iroh-node-id.md
- Why lightweight: Docs-only reconciliation after the Story 64 implementation landed — tick shipped acceptance criteria and set the story state to Implemented. No code changes.
- Risk check: Zero runtime impact (markdown only). The preceding implementation commit is covered by full verification: 350 backend tests passed (incl. 4 new unit + 2 integration identity tests), 7 skipped; `clippy --tests -D warnings` and `cargo fmt --check` clean.
- Follow-up: Story 65 reconciliation on its stacked branch; the one-time identity change on upgrade is documented in the story's Migration Plan and `specs/endpoint-runtime.md` § "Node Identity Persistence".
