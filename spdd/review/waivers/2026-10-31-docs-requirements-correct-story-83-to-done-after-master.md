## 2026-10-31 — docs(requirements): correct Story 83 to Done after master verification

- Scope: requirements/[User-story-83]web-ui-terminology-dictionary.md (State Defined -> Done, Readiness records the evidence, Progress trimmed to what shipped), requirements/README.md (regenerated), requirements/[User-story-103]owner-restart-stalls-live-sync-on-live-hosts.md (prettier-only indent fix), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Backlog hygiene — the card read `Defined` although PR #68 shipped the story on 2026-10-28; docs-only state correction with no code, spec or dependency change.
- Risk check: No product code touched. Every Progress claim was re-verified against `origin/master`: the i18n dictionary files and accessor are present, 229 unit tests pass across 30 files, `pnpm lint` and `pnpm format:check` are clean, the banned-wording grep over `packages/web/src/client` is empty, and the ui-smoke finding 7/9/11 tests carry no `test.fail`.
- Follow-up: the functional e2e suite was not re-run here (it needs a compiled backend); the next full gate run covers it.
