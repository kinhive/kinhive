## 2026-11-01 — docs(requirements): file five stories from the 2026-10-31 burndown audit

- Scope: `requirements/[User-story-115]` … `[User-story-119]` (new), `requirements/README.md` (regenerated), this waiver entry.
- Why lightweight: requirements-only card filing — no code, schema, spec or CI change; each card records an audit finding that already exists as a published analysis file.
- Risk check: every `file:line` anchor was re-read at the merge of #140 before the card was written; numbers claimed through `scripts/spdd-next-story.sh` (115-119, atomic ref reservation); `scripts/check-story-numbers.sh` clean; the four candidates already carried by open PRs (#144, #145) were deliberately not carded to avoid duplicate work items.
- Follow-up: cards 115 and 118 carry spec wording (AUTH-003 extension, transport-enforcement statement) that lands with their implementation, not with this PR.
