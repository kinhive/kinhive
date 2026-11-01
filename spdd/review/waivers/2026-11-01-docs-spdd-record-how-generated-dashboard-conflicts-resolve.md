## 2026-11-01 — docs(spdd): record how generated dashboard conflicts resolve

- Scope: `docs/spdd-workflow-reference.md` (merge-conflict note for derived files).
- Why lightweight: documentation only.
- Risk check: the union driver behaviour was reproduced (two branches inserting dashboard rows rebase without a conflict; both rows survive and the generator normalises them).
- Follow-up: none.
