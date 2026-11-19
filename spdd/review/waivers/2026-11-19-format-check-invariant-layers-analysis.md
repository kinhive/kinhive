## 2026-11-19 — docs(spdd): re-pad the invariant-layers analysis tables

- Scope: `spdd/analysis/GGQPA-XXX-20261118-[Analysis]-invariant-layers-and-idea-base.md`
- Why lightweight: formatting fix with a mechanical root cause — the file's markdown tables were authored with padding borrowed from a wider neighbour cell, so `pnpm format:check` (prettier) rewrote every table on `main` since #527 merged
- Risk check: the diff is table padding plus the delimiter dash runs; `git diff -w` leaves only those five delimiter lines, and no cell text, prose, or diagram body changes, so the rendered document is identical
- Follow-up: none
