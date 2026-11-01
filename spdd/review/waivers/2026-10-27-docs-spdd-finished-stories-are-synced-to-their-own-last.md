## 2026-10-27 — docs(spdd): finished stories are synced to their own last commit

- Scope: .github/copilot-prompts/spdd-sync.md, docs/spdd-guideline-audit-checklist.md
- Why lightweight: Docs only. `/spdd-sync` reads a finished story's code at the story's last commit instead of HEAD, never edits a finished story's requirements or analysis, and turns decided open items into a `## Follow-ups` list; the audit checklist's removal item records a supersession on the removing change instead of editing a `Done` story.
- Risk check: no code or hook change; the workflow reference and `.github/copilot-instructions.md` do not restate either rule, so the prompt and the checklist stay the single homes.
- Follow-up: none.
