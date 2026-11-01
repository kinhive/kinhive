## 2026-10-27 — docs(spdd): state the living-spec conventions

- Scope: docs/spdd-workflow-reference.md, .github/copilot-instructions.md
- Why lightweight: Docs only. Consolidates the spec conventions that Story 92 and the existing specs already follow (BCP 14 keywords in capitals, bold append-only statement IDs, `Spec: … [ID]` test citations, **Not met:** for tracked gaps, lifecycle matrices with a restart column, trust boundaries, Mermaid diagrams) into one section of the canonical workflow doc; the always-on test-annotation rule gains the ID list in place.
- Risk check: no code or hook change; `.github/copilot-instructions.md` keeps its line count (one line amended in place).
