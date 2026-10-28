# REASONS Canvas: Advisory Fire Recording and FP Rate

## Linked Work Items

- GH-61 — Let `Behavior-Changed: no` answer the advisory behavior lint and count as a judged false positive
- User Story 95 — Advisory Fire Recording and FP Rate (`requirements/[User-story-95]advisory-fire-recording-and-fp-rate.md`)
- Analysis — `spdd/analysis/GH-61-202610282053-[Analysis]-advisory-fire-recording-and-fp-rate.md`

## R — Requirements

### Goal

Record every advisory behavior-lint fire, with the author's spurious judgment, in the commit it flagged, and measure the FP rate per check from history.

### In Scope

- `Behavior-Changed: no` semantics and unknown-value warning in the commit-msg gate.
- Behavior-lint detection (path heuristic + AST lint) moved from pre-commit into the commit-msg gate.
- `Advisory-Fire:` trailer recording, idempotent across re-runs.
- Path signals scoped to `packages/*/src/` diffs and staged `*.cedar` files.
- `scripts/advisory-fire-rate.sh`.
- Docs: workflow reference, copilot instructions, audit checklist, commit template.

### Out of Scope

- Blocking on any advisory check.
- Changing the AST lint's detection or the path heuristic's regexes.
- LLM/SLM checks; backfilling history.

### Acceptance Criteria

See Story 95 § "Acceptance Criteria" (11 items); the fixture scenarios in § S — Safeguards map one-to-one to the first seven.

### Non-functional Requirements

- POSIX `sh`, `git`, `grep`, `sed`, `awk`; no new dependencies.
- The gate never blocks on the new logic; existing blocking rules unchanged.
- No commit-msg latency added when no source file is staged.

## E — Entities

```mermaid
classDiagram
    class CommitMessage {
      +string spdd_mode
      +string behavior_changed
      +string advisory_fire
    }
    class AdvisoryFire {
      +list checks
      +bool judged_spurious
    }
    class FireRateReport {
      +int commits_scanned
      +int fires
      +int judged_spurious
      +float fp_rate
      +map per_check
    }
    CommitMessage "1" --> "0..1" AdvisoryFire
    FireRateReport ..> CommitMessage : scans
```

- **CommitMessage.behavior_changed** — `yes`, `no`, absent, or unknown (warned, treated as absent).
- **AdvisoryFire** — serialized as `Advisory-Fire: <checks>[ (judged-spurious)]`. Grammar: `^Advisory-Fire: (path|ast)(, (path|ast))*( \(judged-spurious\))?$`. `checks` emitted in the order `path, ast`. Invariant: written at most once per message; never rewritten.
- **FireRateReport** — derived, never stored. `fp_rate = judged_spurious / fires`, `n/a` when `fires = 0`. A fire listing both checks counts once in the totals and once under each check.

## A — Approach

### Chosen Strategy

Derived commit trailers (analysis Candidate A). The commit-msg gate is the only hook that sees both the staged change and the message, so it computes the fire, appends the trailer, and prints at most one warning. The counter is a read-only `git log` scan.

### Rejected Alternatives

- Side log file — commit-msg is too late to stage it for the current commit; branch conflicts; commit IDs break on rebase.
- Replaying the lint over history — measures today's lint, not the warning the author saw; still needs a trailer for the judgment.
- Keeping detection in pre-commit and only recording in commit-msg — two warnings for one flagged commit, and duplicated detection logic.

### Migration / Rollout

Additive. Measurement starts with the first commit after merge. Rollback is `git revert`; any `Advisory-Fire:` lines already written stay harmless text.

## S — Structure

### New Files

- `scripts/advisory-fire-rate.sh` — the counter.

### Modified Files

- `scripts/hooks/commitmsg-spdd-instruction-gate.sh` — behavior lint, `Behavior-Changed` handling, `Advisory-Fire:` recording.
- `scripts/hooks/advisory-spdd-lint.sh` — remove Check 1 (behavior signals) and Check 3 (AST invocation); keep the archive nudge and Check 2; update the header comment.
- `scripts/hooks/advisory-spdd-lint-ast.mjs` — closing hint line names `Behavior-Changed: yes|no` instead of `yes` only; detection unchanged.
- `docs/spdd-workflow-reference.md` § "Git Commit Conventions" — document `Behavior-Changed: yes|no`, `Advisory-Fire:`, and `scripts/advisory-fire-rate.sh`.
- `.github/copilot-instructions.md` — the `Behavior-Changed` trailer line (line 113) describes `no` and the recorded fire.
- `docs/spdd-guideline-audit-checklist.md` — § 5 FP-rate bullet names `scripts/advisory-fire-rate.sh` instead of "PR comments or commit notes".
- `.gitmessage.spdd.txt` — commented optional trailers `Behavior-Changed: yes|no`, and a note that `Advisory-Fire:` is appended by the gate.

### Removed Files

None.

### External Contracts

- New commit trailer `Advisory-Fire:` (grammar in § E).
- `lefthook.yml` unchanged: job names and commands stay the same.

## O — Operations

### Gate: behavior lint (`commitmsg-spdd-instruction-gate.sh`)

- Preconditions: message passed the required-trailer checks; not a `Merge `/`fixup!`/`squash!` message.
- Steps:
  1. If `staged_files` contains `^specs/`, skip the lint (no fire).
  2. `path` fires when `git diff --cached -U0 -- 'packages/*/src/*'` has an added line matching `\.route\(|\.get\(|\.post\(|\.put\(|\.delete\(` or `StatusCode::(FORBIDDEN|UNAUTHORIZED|NOT_FOUND|CONFLICT)`, or `staged_files` contains a `\.cedar$` path.
  3. `ast` fires when `node` exists and `node scripts/hooks/advisory-spdd-lint-ast.mjs --staged 2>/dev/null` prints non-empty stdout (captured, not echoed directly).
- Postconditions: `checks` is the ordered list of fired checks, possibly empty.
- Error modes: any failure of `node` or the AST script yields no `ast` fire; never blocks.

### Gate: `Behavior-Changed` handling

- `yes` — warns "no specs/ file staged" when `specs/` is not staged; a fired lint is recorded as a kept fire.
- `no` — a fired lint is recorded as judged-spurious instead of warned about.
- Any other value — `WARNING: Behavior-Changed: '<value>' is neither yes nor no.`; then treated as absent.

### Gate: recording and warning

- Preconditions: `checks` non-empty.
- Postconditions:
  - If the message has no `^Advisory-Fire: ` line, append `Advisory-Fire: <checks>` plus ` (judged-spurious)` when `Behavior-Changed` is `no` as a new line at the end of the message file.
  - Warning: absent/unknown → one `[commit-msg-gate] WARNING: advisory behavior lint fired (<checks>) and no Behavior-Changed: trailer answers it.` block with the captured AST lines and a hint to add `Behavior-Changed: yes|no`; `yes` → the specs warning plus one kept-fire record line; `no` → one judged-spurious record line.
- Side effects: writes the commit message file only.
- Exit: 0 unless an existing blocking rule fails.

### `scripts/advisory-fire-rate.sh [<git-log revision args>]`

- Signature: revision args passed through to `git log`; with no arguments, every commit reachable from HEAD is scanned.
- Postconditions: prints

  ```text
  Advisory fire rate (<n> commits scanned):

    fires:            <f>
    judged-spurious:  <s>  (<s/f as %, 1 decimal> of fires)
    per check:
      path: <fp> fires, <sp> judged-spurious (<..>)
      ast:  <fa> fires, <sa> judged-spurious (<..>)
  ```

  A fire listing both checks counts once in the totals and once under each check; with zero records the script prints `no Advisory-Fire: records in range`.

- Side effects: none (read-only).
- Error modes: invalid revision args → `git log` error, non-zero exit.

## N — Norms

- Hook style matches the existing scripts: `#!/bin/sh`, `set -eu`, `[commit-msg-gate]` output prefix, `printf '%s\n' "$msg" | grep -qE` parsing.
- `scripts/advisory-fire-rate.sh` follows the hook script prologue: `#!/bin/sh`, `set -eu`, `git` invocations run in the caller's working directory.
- Trailer names are `Title-Case-Hyphenated`, values lowercase.
- Docs describe current behavior only; no history prose.
- Commit for the implementation: `SPDD: full`, staging this Canvas, the analysis and Story 95.

## S — Safeguards

### Tests (fixture git repo)

Create a temporary repo with `packages/backend/src/`, `docs/` and `specs/`, copy the hook scripts, and call the gate with a message file per scenario:

1. Source diff adding `.route(` + `Behavior-Changed: no` → no lint warning; `Advisory-Fire: path (judged-spurious)`.
2. Same diff, no trailer → exactly one lint warning; `Advisory-Fire: path`.
3. Same diff + `Behavior-Changed: yes` → `Advisory-Fire: path`; the specs warning plus one kept-fire record line.
4. Same diff + a staged `specs/` file → no `Advisory-Fire:`, no warning.
5. Docs-only change containing `.get(` → no fire.
6. `Behavior-Changed: maybe` → unknown-value warning; exit 0.
7. Running the gate twice on the same message file → one `Advisory-Fire:` line.
8. `ast` fire when tree-sitter is available (a new exported function in a `.ts` file under `packages/web/src/`), combined with a `path` fire → `Advisory-Fire: path, ast`; otherwise recorded as not exercised.

Then commit the scenarios in the fixture and run `scripts/advisory-fire-rate.sh` over its history. With all eight scenarios committed the expected report is 5 fires, 2 judged-spurious (40.0% of fires), `path: 5 fires, 2 judged-spurious (40.0%)`, `ast: 1 fires, 1 judged-spurious (100.0%)`.

### Static / Lint Rules

- `sh -n` on the hook scripts, `bash -n` on the counter; `shellcheck` if available.
- `pnpm format:check` for the docs.

### Observability

- Every new message uses the `[commit-msg-gate]` prefix; the record itself is visible in `git log`.

### Rollback Plan

- `git revert` the implementing commit; pre-commit detection returns with `advisory-spdd-lint.sh`.
