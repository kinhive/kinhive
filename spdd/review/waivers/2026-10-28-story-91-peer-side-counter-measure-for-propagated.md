## 2026-10-28 — Story 91: peer-side counter-measure for propagated destructive operations (analysis card)

- Scope: requirements/[User-story-91]peer-opt-out-of-destructive-operations.md, requirements/[User-story-86]purge-share-end-to-end.md, requirements/README.md
- Why lightweight: Requirements-only — one new analysis-scoped user story card (owner request on PR #73: a peer should be able to choose not to apply propagated removals / destructive operations) plus a cross-reference from Story 86 and a regenerated dashboard. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation. State `Deferred` (low priority) and scope limited to a broader analysis, per the owner's instruction to plan this only and think about the approach.
- Follow-up: the analysis deliverable (`spdd/analysis/`) when the card is picked up; it feeds Story 86's owner-purge-propagation decision.
