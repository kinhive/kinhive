## 2026-12-09 — docs(readme): mirror docs/13 in both README maps and guard the EN/PL pairs

- Scope: `README.md`, `README.pl.md`, `scripts/check-docs-parity.mjs`, `scripts/tests/docs-parity.test.sh`, `lefthook.yml`, `package.json`; no runtime source, generated artifact or behaviour change.
- Why lightweight: documentation bookkeeping plus a read-only repository check. Review on #628 flagged that a new docs page reached `docs/README.md` but not the documentation maps in the English and Polish READMEs; the check makes that drift a pre-commit failure instead of a review catch.
- Risk check: `node scripts/check-docs-parity.mjs` exits 0 on the branch and exits 1 on fixtures with the `docs/13` map entry or one `###` heading removed (`scripts/tests/docs-parity.test.sh`); `pnpm exec prettier --check` passes on the touched files.
- Follow-up: CI's "Repository Checks" step runs a fixed explicit list; adding `pnpm check:docs-parity` there is a one-line workflow change the owner must apply (the App has no `workflows` permission).
