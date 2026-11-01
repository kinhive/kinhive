## 2026-10-31 — docs(specs): ticket state machine diagram (PR #118 review)

- Scope: specs/ticket-lifecycle.md (§ Ticket State Machine: Mermaid `stateDiagram-v2` of the reducer's transitions), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Docs-only addition answering the owner's PR #118 review note that Story 13's card asks for the re-issue state diagram in this file. The graph restates `ticket_reducer.rs`'s `reduce` match arms already tabulated in the matrix below it — no code, API, schema or policy change.
- Risk check: Zero runtime impact. No new `specs/... § "..."` references, so `check-spec-links` / `check-spec-ids` coverage is unchanged; the block is documentation-only.
- Follow-up: none.
