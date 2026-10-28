# Analysis: Advisory fire recording and FP rate

## Business Input

Source: GitHub issue GH-61, "Let Behavior-Changed: no answer the advisory behavior lint and count as a judged false positive". The owner approved the design shape described below.

- **Today:** the commit-msg gate reads an optional `Behavior-Changed:` trailer and only `yes` has an effect. The advisory lints warn in pre-commit, independently of the trailer. The audit checklist needs a measured FP rate before an advisory check can block, and for deterministic checks it points at "PR comments or commit notes", which nothing collects.
- **Proposal:** accept `Behavior-Changed: no`; when the lint fires and the trailer says `no`, the commit-msg hook records a judged-spurious fire; a small script counts fires and spurious fires over a commit range. Optionally consolidate the pre-commit warning into the commit-msg one.
- **Why:** GH-58 asks how often the advisory warnings match changes that really needed a spec update. The measured precision, for the path heuristic and the AST lint separately, is the evidence for that question.

## Linked Work Items

- GH-61 — this analysis.
- User Story 95 (`requirements/[User-story-95]advisory-fire-recording-and-fp-rate.md`).
- **Related:** GH-58 (precision question), Story 28 (guardrails, Phase 5 deterministic baseline), Story 41 (AST lint).

## Project Fingerprint

- **Hooks:** lefthook (`lefthook.yml`). `pre-commit` runs `scripts/hooks/advisory-spdd-lint.sh` in parallel with other jobs; `prepare-commit-msg` runs `scripts/hooks/prepare-commit-msg-spdd-template.sh`; `commit-msg` runs `scripts/hooks/commitmsg-spdd-instruction-gate.sh {1}`.
- **Shell:** POSIX `sh` with `set -eu` in the hook scripts; Node for `scripts/hooks/advisory-spdd-lint-ast.mjs` (web-tree-sitter, dynamic `import()`).
- **Commit template:** `.gitmessage.spdd.txt`, installed by `pnpm setup:git-commit-template` (`package.json`).
- **No test harness for hooks:** verification is a fixture git repo, as in earlier SPDD tooling stories.

## Relevant Codebase Surface

| Concept                     | Location                                                                                                   | Current behavior                                                                                                                                                                                                                                                        |
| --------------------------- | ---------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Trailer gate                | `scripts/hooks/commitmsg-spdd-instruction-gate.sh`                                                         | Skips `Merge `/`fixup!`/`squash!`; requires `SPDD:` and `Instructions-Read:`; reads staged files with `git diff --cached --name-only --diff-filter=ACMR`; `Behavior-Changed: yes` without `specs/` staged warns; other values ignored.                                  |
| Path heuristic              | `scripts/hooks/advisory-spdd-lint.sh` Check 1                                                              | Greps the whole `git diff --cached -U0` for added `.route(`/`.get(`/`.post(`/`.put(`/`.delete(` and `StatusCode::(FORBIDDEN\|UNAUTHORIZED\|NOT_FOUND\|CONFLICT)`; counts staged `*.cedar`; warns when signals > 0 and no `specs/` staged.                               |
| High-risk lightweight check | `scripts/hooks/advisory-spdd-lint.sh` Check 2                                                              | Reads `.git/COMMIT_EDITMSG` (the previous message at pre-commit time) and warns on lightweight + high-risk paths.                                                                                                                                                       |
| SPDD archive nudge          | `scripts/hooks/advisory-spdd-lint.sh`                                                                      | `bash scripts/spdd-archive.sh check --quiet \|\| true`.                                                                                                                                                                                                                 |
| AST lint                    | `scripts/hooks/advisory-spdd-lint-ast.mjs`                                                                 | Invoked by Check 3 with `--staged`, stderr discarded. Scopes to `packages/backend/src/` and `packages/web/src/` `.rs/.ts/.mts/.tsx/.tsrx`; prints only when structural elements changed and no `specs/` staged; always exits 0; silent when tree-sitter is unavailable. |
| FP-rate requirement         | `docs/spdd-guideline-audit-checklist.md` § 5                                                               | "a count of 'advisory fired but author judged spurious' instances, kept in PR comments or commit notes".                                                                                                                                                                |
| Trailer docs                | `.github/copilot-instructions.md` (line 113), `docs/spdd-workflow-reference.md` § "Git Commit Conventions" | `Behavior-Changed: yes\|no` is listed, but only `yes` is described; the workflow reference does not mention the trailer.                                                                                                                                                |
| Commit template             | `.gitmessage.spdd.txt`                                                                                     | Lists `SPDD:` and `Instructions-Read:` only.                                                                                                                                                                                                                            |

Observations verified by reading the code:

- The path heuristic's scope is wider than the AST lint's: it scans docs, scripts and specs, so any staged Markdown containing `.get(` fires it.
- The AST lint's output is the only signal it gives (exit code is always 0), so a caller detects an `ast` fire by non-empty stdout.

## Domain Concepts

### Reuse

- The staged file list the gate already computes (`staged_files`).
- The `specs/`-staged suppression both lints already apply.
- `advisory-spdd-lint-ast.mjs --staged` as-is for detection.
- `git diff --cached` data the gate already reads (staged file list).

### Extend

- `Behavior-Changed:` gains a defined `no` value and an unknown-value warning.
- The gate gains a second `git diff --cached` (source-scoped `-U0` content) and the behavior lint.

### Introduce

- **Advisory fire** — the event "the behavior lint flagged this staged change and no `specs/` file is staged".
- **`Advisory-Fire:` trailer** — `Advisory-Fire: <checks>[ (judged-spurious)]`, `<checks>` a comma-separated subset of `path`, `ast` in that order.
- **Judged-spurious fire** — a fire on a commit carrying `Behavior-Changed: no`.
- **`scripts/advisory-fire-rate.sh`** — read-only counter over `git log` messages.

### Business rules (invariants)

1. A fire is recorded only when at least one check fires and no `specs/` file is staged.
2. `(judged-spurious)` is present if and only if the message carries `Behavior-Changed: no`.
3. An existing `Advisory-Fire:` line is never modified or duplicated.
4. A flagged commit prints at most one advisory warning.
5. The gate never blocks on anything introduced here.
6. Path signals come only from `packages/*/src/` diffs and staged `*.cedar` files.
7. FP rate = judged-spurious fires / recorded fires; unanswered fires count as not spurious.

## Strategic Approach

### Candidate A (recommended): Record fires as derived commit trailers

- **Changes:** the commit-msg gate runs the lint and appends `Advisory-Fire:` to the message; `advisory-fire-rate.sh` greps `git log` messages.
- **Pros:** the record lives in the commit it describes; no extra state, files or merge conflicts; survives push, rebase and cherry-pick; any revision range is measurable with plain `git log`.
- **Cons:** adds a machine-written line to messages; amend re-runs the gate against a different staged diff (handled by never overwriting).
- **Effort:** S.

### Candidate B: Append fires to a side log file

- **Changes:** the hook appends one row per fire to a tracked log (e.g. under `spdd/review/`).
- **Pros:** messages stay untouched.
- **Cons:** the hook would have to stage a file during commit-msg, which is too late for the current commit; concurrent branches conflict on the log; rows reference commit IDs that rebase invalidates.
- **Effort:** S–M. Rejected.

### Candidate C: Replay the lint over history

- **Changes:** a script re-runs the lint against each historical commit's diff and joins with `Behavior-Changed:`.
- **Pros:** no new trailer; covers past commits.
- **Cons:** the lint and its regexes change over time, so a replay measures today's lint, not the warning the author saw; the author's judgment still needs a trailer; the AST replay is slow.
- **Effort:** M. Rejected.

### Recommendation

Candidate A. The record lives in the commit it describes and needs no extra state. Detection moves into the commit-msg gate because only commit-msg sees the trailer; this also gives a flagged commit one answerable warning.

```mermaid
flowchart TD
    A[commit-msg gate] --> B{specs staged}
    B -->|yes| Z[no fire]
    B -->|no| C[run path and ast checks]
    C --> D{any check fired}
    D -->|no| Z
    D -->|yes| E{Advisory-Fire present}
    E -->|yes| F[keep existing line]
    E -->|no| G[append Advisory-Fire]
    F --> H{Behavior-Changed}
    G --> H
    H -->|no| I[recorded as judged-spurious]
    H -->|yes| J[specs warning and kept-fire line]
    H -->|absent or unknown| K[lint warning]
```

## Risks & Gaps

- **Reflexive `no`** inflates the FP rate; visible in review.
- **Unanswered fires** make the rate a lower bound; the script prints the raw counts.
- **Amend:** the staged diff on amend is relative to the commit being amended, so a re-run could compute a different `<checks>`; rule 3 keeps the original record.
- **Commits that bypass commit-msg** (merges, `fixup!`/`squash!`, rebase picks without reword) record nothing; they also carry no author judgment, so they are excluded by construction.
- **Node absent:** `ast` never fires, matching current pre-commit behavior.
- **Gap (not addressed):** Check 2 reads `.git/COMMIT_EDITMSG`, which in a linked worktree is not a file path (`.git` is a file). It stays in pre-commit unchanged.
- **Baseline:** history before this change has no `Advisory-Fire:` lines; the measurement window starts at the merge.

## Ready-for-Canvas Checklist

- [x] Business goal and owner-approved design captured
- [x] Hook surface mapped with real paths and current behavior
- [x] Candidates compared; trailer approach recommended
- [x] Invariants stated (recording, suffix, idempotence, one warning, non-blocking, scope)
- [x] Verification scenarios enumerated (fixture repo + rate script + real lefthook commit)
- [ ] Implementation and fixture evidence
