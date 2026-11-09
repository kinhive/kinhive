## 2026-11-09 — chore(spdd): archive a superseded analysis

- Scope: `spdd/analysis/…event-sourcing-adoption-roadmap.md` → `spdd/archive/analysis/`, link rewrites in the reducers analysis, `spdd/archive/User-story-9/…`, `spdd/archive/spdd-migration.md`; `docs/spdd-workflow-reference.md`; `.github/copilot-prompts/spdd-analysis.md`.
- Why lightweight: docs/process only. One superseded analysis is archived by `spdd-archive.sh`, and the workflow/prompt now require a `## Status` block (`State`, `Readiness`, `Source`, plus `Superseded-by` when applicable). No code, spec, behaviour, API or schema change.
- Risk check: `spdd-archive.sh` performed the move and rewrote the references it found; the staged diff is four files plus the move. `pnpm check:spec-links` passes; Prettier passes.
- Follow-up: existing analyses get status headers during the in-place triage (Q7), not in this change.
