## 2026-11-09 — docs(specs): add a TOC and rationale to the UI spec

- Scope: `specs/ui-components.md`.
- Why lightweight: spec structure only. Adds a contents list and a `## Rationale` appendix; every normative statement and its `*-NNN` ID is untouched, and no bound test changes.
- Risk check: `pnpm check:spec-links` passes with 123 normative statements, all with IDs; Prettier passes. The appendix only records decisions already present in the spec.
- Follow-up: `specs/authorization.md` gets the same treatment separately, without renaming its `§` headings (143 section citations).
