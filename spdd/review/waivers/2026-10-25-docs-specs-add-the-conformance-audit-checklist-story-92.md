## 2026-10-25 — docs(specs): add the conformance-audit checklist (Story 92 step 4)

- Scope: specs/conformance-audit.md (new)
- Why lightweight: Docs-only living-doc addition — the repeatable spec-vs-code review checklist (Story 92 migration step 4), seeded with the two spec-gap findings from Story 70 (joiner re-share, revocation cascade) as CONFORM-001/002. No code change; the disputed semantics are recorded as findings for the owner to decide, not codified here.
- Risk check: docs-only, no tests affected. Findings reference real tests in packages/backend/tests/three_peer_transitivity.rs (PR #45).
