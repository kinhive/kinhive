# Lightweight Waiver Entry Template

One entry per lightweight commit, as its own file under `spdd/review/waivers/`,
named `YYYY-MM-DD-<kebab-case-commit-title>.md`. A new entry is a new file —
never append to another branch's entry. The archiver concatenates files older
than the cutoff into `spdd/archive/lightweight-waiver-YYYY-MM.md`.

## YYYY-MM-DD — type(scope): commit title

- Scope: paths changed
- Why lightweight: root-cause bugfix/docs/tooling/hotfix reason
- Risk check: why full REASONS canvas is unnecessary
- Follow-up: any prompt sync or doc updates required later
