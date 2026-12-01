# SPDD Workflow Reference

This document is the **canonical source** for the SPDD workflow. Other files (`.github/copilot-instructions.md`, path-specific instructions) should link here for process details rather than duplicating them.

## Contents

- [Visuals](#visuals)
- [Artifact Roles](#artifact-roles)
- [Classify → Implement → Review](#classify--implement--review)
- [Review Lifecycle](#review-lifecycle)
- [Archiving](#archiving)
- [Guideline Audit](#guideline-audit)
- [File Naming Convention](#file-naming-convention)
- [File Lifecycle](#file-lifecycle)
- [Git Commit Conventions](#git-commit-conventions)
- [Review Workflow](#review-workflow)

## Visuals

Prose carries the reasoning; a visual carries structure, sequence, state, comparison or measurement. Whether to add one is the author's call — a visual earns its place when it makes the reader's job easier, and an empty heading is worse than none. The catalog, platform limits and house style live in the `visual-communication` skill. Places where it usually pays off:

- **PR body** — a flow the prose would have to spell out, a state machine, a before/after of rendered UI, or a measurement whose shape matters.
- **analysis** — a current-state diagram when the change crosses components or moves data.
- **Canvas** — `E` keeps its class/ER diagram; `S`/`O` diagrams when boundaries or the interaction are non-obvious.
- **story** — only when the change alters a flow or a state machine.
- **specs/** — see Living Spec Conventions.
- Text-native first (Mermaid, tables). A screenshot only for rendered pixels, committed under `docs/assets/<slug>/` and referenced from a PR by a commit-pinned URL. Every number carries the command and date that produced it.

## Artifact Roles

| Artifact         | Role                                                               | Mutability                                               |
| ---------------- | ------------------------------------------------------------------ | -------------------------------------------------------- |
| GitHub issues    | Story cards (label `type:story`); business intent, backlog history | Append/supersede; don't rewrite historical intent        |
| `specs/`         | Current observable behavior — test and review contract             | Update in the same change as behavior                    |
| `spdd/analysis/` | Durable context, research, decision rationale                      | Add new analysis when assumptions change                 |
| `spdd/prompt/`   | REASONS Canvas — implementation contract for AI builders           | Living; update via `/spdd-prompt-update` or `/spdd-sync` |
| `spdd/review/`   | Temporary alignment/drift review reports                           | Ephemeral; delete after findings resolved                |
| `spdd/archive/`  | Inactive SPDD artifacts retained for audit                         | Never used for active truth                              |
| `spdd/template/` | Reusable norms and safeguards for canvas generation                | Update as conventions evolve                             |

### Relationship between `specs/` and `spdd/prompt/`

- **`specs/`** describe _what the system currently does_ — observable behavior.
- **`spdd/prompt/`** describe _how to build or modify a feature_ — implementation contract.
- Both are authoritative for their purpose. Neither replaces the other.
- When behavior changes, both must be updated in the same commit.

### Living Spec Conventions

Most of a spec is plain present tense: what the code does now. A few statements are **invariants** — behavior a change has to keep, or change together with the spec on purpose.

- **Normative keywords.** Invariants use MUST, MUST NOT, SHOULD and SHOULD NOT as defined in BCP 14 ([RFC 2119](https://www.rfc-editor.org/rfc/rfc2119), [RFC 8174](https://www.rfc-editor.org/rfc/rfc8174)), and only in capitals. MUST / MUST NOT is absolute: breaking it is a defect. SHOULD / SHOULD NOT holds unless the spec names the exception. Lower-case "must" and "should" carry no weight; MAY is not used, since present tense already says what is allowed.
- **Statement IDs.** Each invariant starts with a bold, stable ID: `**AUTH-001.**` or `**WEBHOST-001 (MUST).**`, three digits. A prefix belongs to one spec file; a file may use one prefix per section (`WEBHOST-`, `WEBPROXY-`, … in `specs/web-infrastructure.md`). IDs are append-only: a reworded statement keeps its ID, and a removed statement's ID is never reused.
- **Bound tests.** A test that proves a statement cites the ID on its `Spec:` line: `/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-001]`. A citation in the file header — above the first line of code — binds every test in that file, and the generated index expands it into one `path::test_fn` entry per test; a citation below the header binds only the declaration it documents, and a helper `fn` is never credited. The spec may also name the test ("Bound test: …"), so the binding reads from both sides. Naming it inline keeps the statement to one line; a bound-test list that needs its own line is written as a nested `  - Bound test:` bullet under the item. The `<!-- invariant: ID -->` marker stays on the statement line — `check-invariants.mjs --write` writes it there — and so does `**Not met:**`. A bound-test clause carries no RFC keyword: the nested bullet is a separate statement block to `check-spec-ids.sh`, so a MUST inside it would read as an unnumbered statement.
- **Unmet invariants.** A statement the code does not meet yet stays in the spec, with `**Not met:**` in the same list item or paragraph, followed by the `CONFORM-NNN` finding or the issue or story that tracks the gap.
- **Invariant sections.** State that outlives a request gets a lifecycle matrix: a state × event table whose cells name the effect and the proving test, with a `restart` column whenever the state outlives a process. Where peer or remote data reaches disk, a query or another user's screen, a trust-boundary section states what is validated, where, and what happens on a violation. [Story 68](https://github.com/kinhive/kinhive/issues/183) plans both for the existing specs.
- **Diagrams.** Mermaid in fenced ` ```mermaid ` blocks, which GitHub renders in files and pull requests. One idea per diagram, around 15 nodes at most; the prose or a table next to it keeps the exact names and values. Prefer a table or a diagram wherever prose would list states, steps or parties. Use `graph` rather than `flowchart` in artifacts that may be read in Azure DevOps, whose parser rejects `flowchart` and most HTML tags.
- **Path rot.** A repo-relative file path in a code span of `specs/*.md` must exist in the tree: `scripts/check-spec-paths.sh` runs inside `scripts/check-spec-links.sh` and fails on a missing path, naming `specs/<file>.md:<line>`. Globs, bare directories and `<…>` placeholders claim no single file and are advisory. A path legitimately absent from the tree (generated at build, supplied by a deployment) is listed in `specs/path-allowlist.txt` as `<path> # <reason>`; the conformance audit prunes entries whose reason is gone.
- **Checking.** `bash scripts/check-spec-ids.sh` reports statements without an ID, IDs defined twice, prefixes shared between spec files, IDs no test cites (except **Not met:** ones) and test citations of IDs no spec defines. It runs at the end of `scripts/check-spec-links.sh` (`pnpm check:spec-links`), and duplicate, uncited and dangling IDs fail that check; unnumbered statements and shared prefixes stay report-only, and `--strict` exits 1 on any finding, for the Story 68 step 6 gate. The [conformance audit](../specs/conformance-audit.md) runs it as its first step.
- **Invariant index.** [`specs/invariants.md`](../specs/invariants.md) lists every statement the specs define, one row each: the ID, a one-sentence statement, a link to the section holding it in full, and the tests that bind it. The owning spec stays authoritative — the index only makes the complete set findable, because an invariant nobody can find is an invariant nobody checks. Each definition also carries an HTML comment marker on the statement line, `<!-- invariant: AUTH-001 -->`, so the intent is readable where the statement lives.

  Both are generated and gated by `node scripts/check-invariants.mjs`, which runs inside `pnpm check:spec-links`. After adding, rewording or removing a statement run `node scripts/check-invariants.mjs --write`; it rewrites the index and inserts the marker. The gate takes its definition of a statement from `check-spec-ids.sh --emit-defs`, so a new `**ID.**` with no row, a row for an ID no spec defines, a link or anchor that does not resolve, a bound test that no longer exists, a missing marker and a stale index each fail. A row is a copy of its source text: change the source, never the row, because the next `--write` replaces the row and a hand edit made only there is silently lost.

  **Limit.** A normative sentence written without a definition-form ID is invisible to this gate, exactly as it is invisible to `check-spec-ids.sh`'s default mode. Give every normative statement an ID and it cannot be lost.

- **Meaning-bearing line breaks.** `proseWrap: "never"` joins a paragraph's lines, so a break that carries meaning gets Markdown structure: a bound-test list is a nested `- Bound test:` bullet, a `Date:`/`State:`/`Story:` metadata header is real bullets under a `## Status` heading (the pattern in `spdd/analysis/GH-406-202611130216-[Analysis]-free-mirrored-path.md`), an `a.`/`b.`/`c.` enumeration is a nested numbered list.

## Classify → Implement → Review

Before making edits, classify the task:

```mermaid
flowchart TD
    START["New task"] --> CLASSIFY{"SPDD full or lightweight?"}
    CLASSIFY -->|Full| IDENTIFY["Identify related artifacts:<br/>issue + specs/ + spdd/prompt/"]
    CLASSIFY -->|Lightweight| WAIVER["Add an entry file under<br/>spdd/review/waivers/"]
    IDENTIFY --> BEHAVIOR{"New behavior?"}
    BEHAVIOR -->|Yes| SPEC["Update specs/ + canvas before/alongside code"]
    BEHAVIOR -->|No refactor| CODE["Change code → /spdd-sync"]
    SPEC --> IMPL["Implement"]
    CODE --> IMPL
    IMPL --> REVIEW["/spdd-code-review"]
    REVIEW --> MERGE["Resolve findings → merge → delete review"]
    WAIVER --> IMPL_L["Implement + commit"]
```

### When to use Full SPDD

- New features with business logic spanning multiple modules
- Architectural changes or new domain concepts
- Changes to sync, reconciliation, permission, or API contract logic

### When to use Lightweight SPDD

- Bug fixes with clear root cause
- Formatting/linting fixes
- Documentation-only changes
- One-off scripts or tooling tweaks
- Dependency updates within semver

## Review Lifecycle

1. **Created**: After `/spdd-code-review` for full SPDD changes.
2. **Active**: While findings are unresolved — blocking merge.
3. **Resolved**: All findings addressed in code. Two options:
   - **Delete** the review file (default for routine reviews).
   - **Archive** to `spdd/archive/` if insights are durable.
4. Prefer a separate AI reviewer from the builder when practical.

## Archiving

`scripts/spdd-archive.sh` archives finished SPDD artifacts so the active directories stop growing monotonically. `spdd/archive/` is created lazily on the first archive and is permanent, read-only history.

| Command                              | What it does                                                         |
| ------------------------------------ | -------------------------------------------------------------------- |
| `spdd-archive.sh check [--quiet]`    | List what is archivable; always exits 0 (pre-commit advisory nudge)  |
| `spdd-archive.sh file <path>`        | Archive one analysis/Canvas/review into `spdd/archive/<type>/`       |
| `spdd-archive.sh waivers [--days N]` | Archive entry files older than N days into monthly logs (idempotent) |

Thresholds (environment-overridable): `SPDD_ARCHIVE_AFTER_DAYS` (default 30) and `SPDD_WAIVER_MAX_ROWS` (default 20).

### What goes to archive

- Done stories (with a living spec) and their Canvas/analysis/review bundle
- Obsolete analysis superseded by newer analysis
- Completed review reports with durable insights
- Canvas for features that shipped and are unlikely to change
- Waiver entry files older than the cutoff (concatenated into monthly logs)

### What stays active

- All `specs/` files (always current behavior — **never archived**)
- All `spdd/prompt/` files for features under active development
- All `spdd/template/` files
- `spdd/analysis/` and `spdd/prompt/` files whose story is not yet Done

### Archive process

1. `spdd-archive.sh file <path>` `git mv`s the analysis/Canvas/review to `spdd/archive/`.
2. It appends a `## Archive` section with `archived:` (and `story:`/`superseded-by:` where they apply).
3. It rewrites relative markdown links and bare repo-path mentions in the moved files and every tracked `.md` that pointed at them.
4. It stages the result for review with `git diff --cached`.

## Guideline Audit

To prevent agent instructions from growing unbounded, every change to SPDD docs, hooks, or always-on instructions runs through the [Guideline Audit Checklist](./spdd-guideline-audit-checklist.md). Summary of the rules it enforces:

1. Before adding new always-on guidance, identify the current canonical location for that topic.
2. Prefer replacing or consolidating older instructions over appending another section.
3. Path-specific instructions link to this document for SPDD workflow rules — they don't repeat them.
4. Periodic audit (codified in the checklist): remove stale instructions that no longer apply.
5. Any new instruction must state what it replaces or why it must be additive.

The checklist itself is the executable form of these rules — it splits per change kind (add / modify / remove / periodic) and keeps an audit log.

## File Naming Convention

### Analysis Files

```
spdd/analysis/{ID}-{TIMESTAMP}-[Analysis]-{description}.md
```

- `GGQPA-XXX-202605021200-[Analysis]-ticket-expiry-automation.md`
- `GH-42-202605031400-[Analysis]-sync-resume-disconnect.md`

Every analysis starts with a `## Status` block: `State:` (`Active`, `Frozen`, `Superseded`, `Closed`), `Readiness:` (what remains before a Canvas; `Canvas-ready` when nothing is open) and `Source:` (the story issue or a short origin note). A superseded record adds `Superseded-by:`. Update `State:` when the lifecycle changes; archive the file with `spdd-archive.sh` when the story closes.

### REASONS Canvas Files

```
spdd/prompt/{ID}-{TIMESTAMP}-[{ACTION}]-{description}.md
```

- `GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md`
- `GH-42-202605031430-[Fix]-sync-resume-after-disconnect.md`
- `baseline-{subsystem}.md` (for pre-existing subsystem baselines)

### Review Files

```
spdd/review/{ID}-{TIMESTAMP}-[Review]-{description}.md
```

### Lightweight Waiver Entries

```
spdd/review/waivers/{YYYY-MM-DD}-{kebab-case-title}.md
```

One file per lightweight commit — never a shared log, so two parallel branches cannot conflict on an entry. The date prefix is the entry date; the archiver concatenates entries older than the cutoff into `spdd/archive/lightweight-waiver-YYYY-MM.md`.

### User Stories

A story card is a GitHub issue: label `type:story` plus exactly one `state:draft|defined|in-progress|partial|blocked|deferred|implemented|done`. Create it before any planning work; the issue number IS the story number (`User Story {issue}: {title}`) and it is allocated by GitHub — there is no allocator and no number to guess.

```bash
gh issue create --label type:story --label state:draft \
  --title "User Story <n>: <title>" --body-file <draft.md>
```

The [Projects v2 board](https://github.com/orgs/kinhive/projects/1) mirrors the issues: the `State` single-select carries the same value as the `state:` label and the `Story` text field carries the story number. Labels are the source of truth; a label change needs the board field updated with it.

Every user story MUST have a `## Status` section with at minimum:

- `State:` — exactly one of: `Draft`, `Defined`, `In Progress`, `Partial`, `Implemented`, `Done`, `Blocked`, `Deferred`. Case-sensitive, no trailing prose. Move qualifiers (e.g. “Phase 1 done”) into the Readiness line.
- `Readiness:` — free-text description of implementation readiness (e.g., “Ready”, “Not started”, “Phases 1-2 complete”, “Not ready (depends on Story X)”).

#### Cards waiting on an owner decision

A card whose next step is the owner's pick — not code, not a design pass — carries the `needs:decision` label **in addition to** its `state:` label, plus a `## Open questions` section directly after `## Status`:

- one numbered question per fork, each naming what it blocks and who owns the answer;
- the options as a list, the recommended one marked, one line of why;
- when the recommendation is the expensive path, the cheap first step and the migration to the target;
- a closing `Answered by:` line naming where the answer is recorded and what happens next (label off, `state:defined`).

The `Readiness:` line repeats the question in one sentence (`Needs an owner decision — …`), so the label, the body and the board agree. `state:blocked` is for an upstream dependency; a card waiting on the owner keeps its real state and is found by label alone: `gh issue list --label needs:decision --state open`. Removing the label happens in the same edit that moves the card forward.

### Story states and transitions

| State         | Meaning                                                                         | Leaves for                                                          |
| ------------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| `Draft`       | Idea, needs refinement                                                          | `Defined` once scope and acceptance criteria exist                  |
| `Defined`     | Specified (scope + acceptance criteria), not started                            | `In Progress`                                                       |
| `In Progress` | Implementation underway                                                         | `Partial`, `Implemented`, `Blocked`                                 |
| `Partial`     | Some phases shipped, the rest deferred — say which in Readiness                 | `Implemented` once the remainder lands                              |
| `Implemented` | Code merged and acceptance criteria ticked, not yet verified in real conditions | `Done` once Readiness records the evidence                          |
| `Done`        | Verified and closed — evidence recorded in Readiness                            | `Archived` via `spdd-archive.sh story` once past the archive cutoff |
| `Blocked`     | Cannot proceed — name the dependency in Readiness                               | the prior state once cleared                                        |
| `Deferred`    | Intentionally postponed — say why in Readiness                                  | `Draft`/`Defined` when revived                                      |

- `Implemented` is a waiting room, not a resting place: a card may sit there only while its verification is genuinely pending. It carries exactly one `verify:*` label naming the surface its claim is proven on, plus a `## Verification` section naming the exact check. Older than `SPDD_ARCHIVE_AFTER_DAYS` it must get either the evidence (`Done`) or an explicit `Deferred`/`Blocked` with the reason in Readiness; the queue drainer reports it as `OVERDUE` rather than letting it rot silently.
- Only a verification card moves `Implemented` → `Done`. The implementing card stops at `implemented`; close-out is a separate, independent check whose evidence lands on the issue (comment + `## Status`), not in a commit.

#### `In Progress` is a lease, not a bookmark

`In Progress` exists so two people (or two agents) do not start the same story at once. It is therefore held by EVIDENCE, never by memory:

- **Taken** when a card is created for the story — the queue drainer flips `Defined` → `In Progress` in the same turn it creates the card, and a human picking a story up by hand sets the label before the first edit.
- **Held** while a live card (any status but `done`/`archived`) or an open PR claims the issue.
- **Released** back to `Defined` when that evidence disappears — the card finished without shipping anything, or was archived — and after 48 hours when there is no card and no PR at all, which is the window a hand-set claim gets before the queue takes the issue back.
- **Never** on a `type:initiative`: a standing goal is `In Progress` for its whole life, so it is exempt from the lease.

The reconciliation runs in the queue drainer (`LEASE`), so a forgotten label cannot hide a story forever and a missing one cannot let a second worker start it. Manual label edits still work — they just have to happen before the first edit, not after the PR.

#### Verifying a card (Implemented → Done)

Every card declares its verification contract before implementation starts:

- **`verify:*` label** — exactly one of:
  - `verify:tooling` — hooks, lint, CI configuration, scripts, process stories: the claim is proven by running the tooling itself;
  - `verify:docs` — the deliverable is the published artifact: reading and checking it (link/spec-link checkers, rendering) proves the claim;
  - `verify:e2e` — UI flows proven by the Playwright suite in `packages/web/e2e/` against a locally started stack;
  - `verify:live` — sync, sharing, ticket and web-perimeter behaviour measured on the two-host deployment (`host-a`/`host-b`, deployed through the `infra/` playbooks);
  - `verify:peer` — a third local backend joining the hosts, for multi-peer download, transitive re-share and swarm rules.
- **`## Verification` section** in the issue body: `Surface:`, `How:` (the exact command or click path, and the worktree/branch it runs against), `Evidence:` (what output proves the claim: test names, exit codes, measured values, artifact path), plus an `AC -> check` line per acceptance criterion. A bug without acceptance criteria states its repro plus a regression check.

The verifier is not the implementer: it never edits implementation code, never merges, never deploys. It runs the contract against the merged state and records the raw output, exit codes, test names and the SHA in one issue comment whose first line is:

```
<!-- hermes:verify v1 result=pass|fail|inconclusive surface=<surface> sha=<sha> attempt=<n> -->
```

Outcomes:

- **PASS** — `## Status` becomes `State: Done`, `Readiness: Verified <date> against <sha> via <surface>: <what was measured>. Evidence: <comment URL>`; the label moves to `state:done`, the board field follows, and the issue is closed.
- **FAIL, first attempt** — the issue returns to `state:defined` with a `### Verification failure` subsection naming the failing acceptance criterion, the command and its output. Rework is then ordinary implementation work.
- **FAIL, second attempt** — `state:partial`, with the failing criteria named in Readiness.
- **INCONCLUSIVE** — environment down, flake or missing credentials: the issue stays `implemented`, the attempt is recorded, and the verification card is blocked on the named cause.

`spdd-archive.sh check` still reports _implemented awaiting close-out_; that report is the sweep for cards the queue has not reached yet.

The `## Status` section keeps the readiness narrative in the issue body; the machine-readable state lives in the `state:` label (and on the board's `State` field), so nothing has to parse the prose.

### Conventions

- **ID**: GitHub issue number (e.g., `GH-42`) or `GGQPA-XXX` if no issue
- **TIMESTAMP**: `YYYYMMDDHHmm` format
- **ACTION**: `[Feat]`, `[Fix]`, `[Refactor]`, `[Test]`, `[Docs]`

## File Lifecycle

```mermaid
flowchart TD
    ISSUE["issue (type:story)"] -->|/spdd-analysis| ANA["spdd/analysis/*.md"]
    ANA -->|/spdd-reasons-canvas| CANVAS["spdd/prompt/*.md"]
    CANVAS -->|/spdd-generate| CODE["Source code"]
    CODE -->|/spdd-code-review| REVIEW["spdd/review/*.md"]
    CODE -->|refactoring| CODE
    CODE -->|/spdd-sync| CANVAS
    CANVAS -->|requirement change| CANVAS
    CANVAS -->|/spdd-prompt-update| CANVAS
    CANVAS -->|/spdd-generate| CODE

    style CANVAS fill:#f9f,stroke:#333,stroke-width:2px
    style CODE fill:#bbf,stroke:#333,stroke-width:2px
```

### Retention Rules

| Artifact             | Retention                            | Notes                                                                |
| -------------------- | ------------------------------------ | -------------------------------------------------------------------- |
| `spdd/prompt/*.md`   | Until its story is archived          | Evolves with code — the primary SPDD artifact                        |
| `spdd/analysis/*.md` | Until its story is archived          | Strategic context for future reference                               |
| `spdd/review/*.md`   | **Ephemeral**                        | Delete after findings addressed and code merged                      |
| GitHub issues        | Closed at `Done`, after verification | `Implemented` issues stay open until a verification card closes them |
| `spdd/template/*.md` | **Permanent**                        | Reusable norms/safeguards; update as conventions evolve              |
| `spdd/archive/`      | **Permanent (read-only history)**    | Where archived artifacts land; never used for active truth           |
| `specs/`             | **Never archived**                   | Always current behavior                                              |

## Git Commit Conventions

### Commit Template (Recommended)

Configure the repository commit template locally:

```bash
pnpm setup:git-commit-template
```

Notes:

- `prepare-commit-msg` appends SPDD trailer lines when missing.
- `commit-msg` gate validates trailer correctness (`SPDD`, `Instructions-Read`, `SPDD-Reason` when lightweight) and the optional trailer values (`SPDD-Prompt:`, `Behavior-Changed: yes|no`).
- The advisory behavior lints (path heuristic + tree-sitter AST) run in the `commit-msg` gate so one warning can be answered by the trailer: `Behavior-Changed: no` states the flagged commit is behavior-neutral, `yes` states it changed behavior. Every fire is recorded as an `Advisory-Fire: <checks>[ (judged-spurious)]` trailer, where `<checks>` is a comma-separated subset of `path`, `ast`.
- The same gate names the owning spec: for staged files under the gated globs it prints up to three `Owning spec(s): specs/<file>.md § "<heading>" [ID, ID]` lines, derived on the fly from path mentions in `specs/*.md` and from `Spec:` citations in the staged files. It stays silent when no staged file resolves to an owner and never changes the exit code. `node scripts/spec-owner.mjs --list-unowned <rev-range>` reports changed source files with no owner; `--self-test` proves the lookup on a fixture.
- `scripts/advisory-fire-rate.sh [<git-log revision args>]` counts recorded fires and judged-spurious ones per check over a commit range — the measured false-positive rate that [the audit checklist](./spdd-guideline-audit-checklist.md) § "When promoting an advisory check to blocking" requires before an advisory check may block.
- When a work session finishes with repository changes, commit and push the completed work before handing off unless the user explicitly asks to leave it local. Keep commits atomic and include the required SPDD artifact or lightweight waiver so hooks can validate the change.

```bash
# Analysis phase
docs(spdd): analyze ticket-expiry-automation feature

# Canvas creation
docs(spdd): create REASONS canvas for ticket-expiry-automation

# Code generation (prompt + code together — co-commit rule)
feat(tickets): implement ticket expiry automation

  SPDD: spdd/prompt/GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md

# Prompt update (requirement change → prompt → code)
feat(tickets): add configurable expiry duration

  SPDD: updated GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md

# Code refactoring + sync back to prompt
refactor(tickets): extract expiry check into service

  SPDD: synced to GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md
```

## Review Workflow

### When to Review Prompts vs. Code

```mermaid
flowchart LR
    subgraph "Prompt Review (Design)"
        A["REASONS Canvas created"] --> B["Business intent aligned?"]
        B --> C["Entities accurate?"]
        C --> D["Safeguards complete?"]
        D --> E["Approve → generate code"]
    end

    subgraph "Code Review (Implementation)"
        F["Code generated"] --> G["/spdd-code-review"]
        G --> H{"Findings?"}
        H -->|Logic issue| I["/spdd-prompt-update → /spdd-generate"]
        H -->|Style issue| J["Refactor → /spdd-sync"]
        H -->|None| K["Merge"]
    end

    E --> F
```

### Canvas Review Checklist (Abstraction First)

- [ ] Requirements capture core intent, not feature list
- [ ] Entities reflect real domain (verify with Mermaid diagram)
- [ ] Any structure or operation diagram agrees with the Entities diagram
- [ ] Approach is sound and addresses core problem
- [ ] Structure fits existing module hierarchy
- [ ] Operations are atomic, testable, ordered by dependency
- [ ] Norms encode project standards (reference templates, not generic practices)
- [ ] Safeguards define what NOT to do (negative space)

### Canvas Review Checklist (Alignment)

- [ ] Business value clear and stated for specific audience
- [ ] Domain terms consistent with UI Terminology table
- [ ] Acceptance criteria testable with concrete examples
- [ ] Out-of-scope explicitly stated
- [ ] Upstream dependencies identified
- [ ] Legacy constraints acknowledged

### Post-Generation Review Checklist (Iterative)

- [ ] Prompt and code consistent — no drift
- [ ] Module boundaries respected
- [ ] No magic numbers, long functions, or code smells
- [ ] Imports correct and minimal
- [ ] No hallucinated APIs or invented dependencies
- [ ] Tests added or updated
- [ ] Verification checklist passed (fmt, clippy, test)
