## 2026-11-13 — fix(spec): make the spec-ID citation gate deterministic

- Scope: `scripts/check-spec-ids.sh` (both `... | grep -qx` membership tests replaced with
  associative-array lookups; the `grep -oE | awk` citation index replaced with one deterministic
  awk pass; new `--self-test`), `spdd/review/waivers/2026-11-13-spec-ids-determinism.md`.
- Why lightweight: root-cause bugfix in a repo-internal gate script with a measured transcript — the
  gate reported a cited ID as uncited at random and failed CI (#473). No application runtime, API,
  specification or finding semantics change.
- Risk check: `bash scripts/check-spec-ids.sh` is byte-identical across 40 consecutive runs
  (`180 IDs: 175 cited by tests, 5 not met, 0 finding(s) above.`); the citation index is
  byte-identical to the old pipeline's 438 refs, so no finding moves. `--self-test` passes and is
  non-vacuous (it fails against three seeded regressions: the original `grep -oE`/stale-`loc` pair,
  a naive boundary-less ID scan, and a `loc` that survives across records). `pnpm check:spec-links`
  is green 10/10 on `main` and 10/10 on a branch that adds an ID with its citation (181 IDs, 176
  cited). Semantics preserved: a duplicate ID, an uncited ID and a dangling citation each still exit
  1, and deleting the only citation of an ID in a scratch copy still fails and names it.
  `bash -n` is clean.
- Follow-up: `scripts/check-spec-links.sh:140` has the same `producer | grep -Fxq` shape under
  `set -euo pipefail`, but its producer is 1.2 KB against a 64 KB pipe buffer — measured 0/2000
  failures, so it is left alone. Revisit only if that heading set ever grows past the buffer.
