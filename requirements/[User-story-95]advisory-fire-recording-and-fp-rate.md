# User Story 95: Advisory Fire Recording and FP Rate

## Status

- State: Done
- Readiness: Verified by running the tooling itself: 11/11 fixture scenarios green (judged-spurious record, single unanswered-fire warning, kept-fire record with `yes`, `specs/` suppression, docs-only non-fire, unknown-value warning, amend idempotence, `path, ast` record) and `scripts/advisory-fire-rate.sh` over the fixture history (5 fires, 2 judged-spurious 40.0%; path 5/2, ast 1/1); the PR commits pass the lefthook gates without `--no-verify`.
- Related: GH-61, GH-58 (open question on advisory-warning precision), Story 28 (SPDD AI-first workflow guardrails), Story 41 (tree-sitter advisory SPDD lint)

## Story

As a maintainer deciding whether an advisory SPDD check may become blocking,
I want every advisory behavior-lint fire recorded in the commit it flagged, together with the author's judgment when the fire was spurious,
so that the false-positive rate required by `docs/spdd-guideline-audit-checklist.md` § "When promoting an advisory check to blocking" is measured from git history, separately for the path heuristic and the AST lint.

## Problem

- `scripts/hooks/commitmsg-spdd-instruction-gate.sh` reads an optional `Behavior-Changed:` trailer, but only `yes` has an effect (a warning when no `specs/` file is staged). Any other value is silently ignored.
- The behavior lints run in pre-commit (`lefthook.yml` job `advisory-spdd-lint`): `scripts/hooks/advisory-spdd-lint.sh` greps the whole staged diff for `.route(` / `.get(` / `.post(` / `.put(` / `.delete(` and `StatusCode::(FORBIDDEN|UNAUTHORIZED|NOT_FOUND|CONFLICT)` and checks for staged `*.cedar` files; it then calls `scripts/hooks/advisory-spdd-lint-ast.mjs --staged`. Pre-commit runs before the message exists, so the warning cannot be answered by a trailer.
- The path heuristic scans every staged file, so a docs or tooling change containing `.get(` fires it.
- `docs/spdd-guideline-audit-checklist.md` § 5 asks for a deterministic check's FP rate "kept in PR comments or commit notes"; nothing writes or collects those notes, so GH-58's precision question has no evidence source.

## Desired Outcome

1. `Behavior-Changed: no` is a recognized value: the author judges the flagged commit behavior-neutral. The gate warns on any value other than `yes` or `no`.
2. Detection runs in the commit-msg gate. When the lint fires on the staged change (no `specs/` staged), the gate appends `Advisory-Fire: <checks>[ (judged-spurious)]`, where `<checks>` is a comma-separated subset of `path` and `ast` (e.g. `Advisory-Fire: path, ast (judged-spurious)`). The suffix is added when the message carries `Behavior-Changed: no`. An existing `Advisory-Fire:` line is never overwritten.
3. A flagged commit gets exactly one warning: the lint warning without a trailer, the existing specs warning with `yes`, none with `no`.
4. Path signals are scanned only in staged source diffs (`packages/*/src/` plus `*.cedar`); docs and tooling never fire.
5. `scripts/advisory-fire-rate.sh [<git-log revision args>]` reports commits scanned, recorded fires, judged-spurious fires, FP rate, and a `path` / `ast` breakdown.

## Migration Plan

1. Move the behavior-signal check and the AST invocation from `scripts/hooks/advisory-spdd-lint.sh` into `scripts/hooks/commitmsg-spdd-instruction-gate.sh`; `advisory-spdd-lint.sh` keeps the SPDD-archive nudge and the lightweight-on-high-risk-paths check.
2. Add `Behavior-Changed: no` handling, unknown-value warning, and `Advisory-Fire:` recording to the gate.
3. Add `scripts/advisory-fire-rate.sh`.
4. Update `docs/spdd-workflow-reference.md`, `.github/copilot-instructions.md`, `docs/spdd-guideline-audit-checklist.md`, `.gitmessage.spdd.txt`.
5. Verify in a fixture git repo, then commit through the real lefthook gates.

Existing history carries no `Advisory-Fire:` lines; measurement starts with the first commit after this change lands. No rewrite of history.

## Verification

- Fixture git repo exercising the gate: fire + `Behavior-Changed: no` records `(judged-spurious)`; fire without trailer warns once and records; fire + `yes` records and keeps the specs warning; `specs/` staged suppresses the fire; a docs-only change with `.get(` in text does not fire; an unknown `Behavior-Changed` value warns; re-running the gate does not duplicate the `Advisory-Fire:` line.
- `scripts/advisory-fire-rate.sh` over the fixture history reports the expected counts and per-check rates.
- The implementing commit passes the repo's lefthook gates.

## Risks

- **Authors answer `no` reflexively** — the rate becomes optimistic. Mitigated by the record being visible in `git log` and reviewable in the PR.
- **Unanswered fires** count as not spurious, so the FP rate is a lower bound. Accepted; the script reports the counts it is computed from.
- **Amend re-runs the gate against a different staged diff** — mitigated by never overwriting an existing `Advisory-Fire:` line.
- **AST lint latency moves into commit-msg** — it already returns early when no `.rs`/`.ts`/`.mts`/`.tsx`/`.tsrx` file under `packages/backend/src/` or `packages/web/src/` is staged.

## Out of Scope

- Promoting any advisory check to blocking.
- Changing the AST lint's detection logic or the path heuristic's regexes.
- LLM/SLM advisory checks and `spdd/review/advisory-fp-log.md`.
- Backfilling fire records into existing history.

## Acceptance Criteria

- [x] Given a staged source diff that fires the path heuristic and a message with `Behavior-Changed: no`, When the commit-msg gate runs, Then it prints no lint warning and appends `Advisory-Fire: path (judged-spurious)`.
- [x] Given a firing staged diff and no `Behavior-Changed:` trailer, When the gate runs, Then it prints exactly one lint warning naming the fired checks and appends `Advisory-Fire: <checks>` without suffix.
- [x] Given a firing staged diff and `Behavior-Changed: yes`, When the gate runs, Then it appends `Advisory-Fire: <checks>` and prints the existing "no specs/ file staged" warning plus one kept-fire record line.
- [x] Given a firing source diff with a `specs/` file staged, When the gate runs, Then nothing is recorded or warned.
- [x] Given a docs-only staged change containing `.get(`, When the gate runs, Then the lint does not fire.
- [x] Given `Behavior-Changed: maybe`, When the gate runs, Then it warns that the value is not `yes|no`, and the commit is not blocked.
- [x] Given a message already containing an `Advisory-Fire:` line, When the gate runs again, Then the line is unchanged and not duplicated.
- [x] Given `scripts/hooks/advisory-spdd-lint.sh`, When inspected, Then it contains only the SPDD-archive nudge and the lightweight-on-high-risk-paths check.
- [x] Given a commit range, When `scripts/advisory-fire-rate.sh <range>` runs, Then it prints commits scanned, recorded fires, judged-spurious fires, FP rate, and per-check (`path`, `ast`) fires and FP rates.
- [x] Given `docs/spdd-workflow-reference.md` § "Git Commit Conventions", `.github/copilot-instructions.md`, `docs/spdd-guideline-audit-checklist.md` § 5 and `.gitmessage.spdd.txt`, When read, Then they document `Behavior-Changed: yes|no`, `Advisory-Fire:`, and the checklist FP-rate bullet names `scripts/advisory-fire-rate.sh`.
- [x] Given the implementing commit, When committed through lefthook, Then all gates pass without `--no-verify`.
