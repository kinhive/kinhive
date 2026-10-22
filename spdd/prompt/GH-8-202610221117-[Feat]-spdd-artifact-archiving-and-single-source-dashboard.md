# REASONS Canvas: SPDD Artifact Archiving and Single-Source Dashboard Cells

## Linked Work Items

- GH-8 — SPDD: archive finished stories, analyses, Canvases and reviews (not only waivers); single-source dashboard cells
- User Story 62 — SPDD Artifact Archiving and Single-Source Dashboard Cells

## R — Requirements

### Goal

Archive finished SPDD artifacts and generate the dashboard from a single source of truth for states and cell markup.

### In Scope

- `scripts/spdd-archive.sh` with `check [--quiet]`, `story <n> [--force] [extra-path...]`, `file <path> [--superseded-by <path>]`, `waivers [--days N]`.
- `scripts/spdd-common.sh` sourced by the archiver, the status hook, and the dashboard generator.
- Dashboard: Archived section, git-ignored skip, single helper per cell kind, active + archived footer counts.
- Removal of `scripts/archive-waiver-entries.sh` and repointing its callers.
- Docs: retention table + "Archiving" section; one pointer line in `spdd/review/lightweight-waiver.md`.

### Out of Scope

- Story → YAML frontmatter migration.
- Archiving `specs/` or `spdd/template/`.
- LLM/SLM-backed guardrails.

### Acceptance Criteria

- [ ] Given a Done story with a living spec older than the cutoff, When `spdd-archive.sh story <n>` runs, Then the bundle moves to `spdd/archive/<story-id>/…`, links are rewritten, and the dashboard gains an Archived row.
- [ ] Given a non-Done story or one with no living spec, When `story` runs without `--force`, Then it refuses and exits non-zero.
- [ ] Given a rerun, When `waivers` or `story` runs again, Then no duplicates and no new diffs are produced.
- [ ] Given `--days` is non-numeric or negative, When `waivers --days X` runs, Then it rejects the value.
- [ ] Given any `.md` referencing a moved file, When the move runs, Then its link is rewritten and nothing else changes (byte-for-byte).

### Non-functional Requirements

- Portability: bash + coreutils + awk + git only; works under Git-for-Windows gawk (BINMODE=3) and GNU.
- Idempotency: every subcommand is safe to rerun.
- Performance: only open files that mention a moved basename.

## E — Entities

```mermaid
classDiagram
    class Story {
      +int number
      +string slug
      +State state
      +string title
      +ArchiveSection archive
    }
    class ArchiveSection {
      +string archived_date
      +string superseded_by
      +string story
    }
    class WaiverEntry {
      +date date
      +string header
      +string body
    }
    class ReviewFile {
      +path path
      +date last_commit
    }
    class spdd_common {
      +string ALLOWED_STATES
      +map state_to_badge
      +fn cell_story()
      +fn cell_spec()
      +fn cell_badge()
    }
    Story "1" --> "0..1" ArchiveSection
    spdd_archive ..> Story : moves
    spdd_archive ..> WaiverEntry : archives
    spdd_archive ..> ReviewFile : archives
    spdd_archive ..> spdd_common : sources
```

- **Story** — a `requirements/[User-story-N]<slug>.md` file. Invariant: `## Status` has a valid `State:`; archivable only when `Done` + living spec. Lifecycle: Draft→Defined→In Progress→Partial→Implemented→Done→Archived.
- **ArchiveSection** — a `## Archive` section appended to an archived story holding `archived:`, `superseded-by:`, `story:` lines. Invariant: `archived:` date is set exactly once.
- **WaiverEntry** — a `## YYYY-MM-DD` block in `lightweight-waiver.md`. Lifecycle: active → archived (monthly file).
- **ReviewFile** — a `spdd/review/*.md`. Archivable when `git log -1 --format=%cs` is before the cutoff.
- **spdd_common** — sourced library; single definition of the state set, badge map, and cell builders. Invariant: no other file re-declares them.

## A — Approach

### Chosen Strategy

Port the pilot-repo `spdd-archive.sh` as one bash script with four subcommands, backed by a sourced `spdd-common.sh`. Store archive metadata in a `## Archive` section (not frontmatter) so the existing sed-based parsers keep working and no 61-file migration is needed. All moves are `git mv`, add metadata, rewrite inbound/outbound relative links and bare repo-path prose, then regenerate the dashboard once and prettier-format at the end.

### Rejected Alternatives

- YAML frontmatter migration — cleaner long-term but rewrites 61 stories and every parser; split into a separate story.
- Per-artifact archiver scripts — multiplies sources of truth; contradicts single-script intent.
- Rewriting files in place with `printf '%s\n'` — silently adds a final newline to files that lack one; rejected in favor of byte-for-byte temp-file + `cmp -s`.

### Migration / Rollout

No data migration; scripts are additive until `archive-waiver-entries.sh` is deleted in the same PR. Rollback = `git revert` (pure file moves, all reversible). `spdd/archive/` is created lazily on first archive.

## S — Structure

### New Files

- `scripts/spdd-common.sh` — sourced: `ALLOWED_STATES`, state→badge map, cell helpers.
- `scripts/spdd-archive.sh` — the four-subcommand archiver.

### Modified Files

- `scripts/hooks/story-status-check.sh` — source `spdd-common.sh` instead of its own `ALLOWED_STATES`.
- `scripts/generate-requirements-dashboard.sh` — source `spdd-common.sh`; helper-built cells; Archived section; skip git-ignored; footer counts.
- `scripts/hooks/advisory-spdd-lint.sh` — add `bash scripts/spdd-archive.sh check --quiet || true`.
- `docs/spdd-workflow-reference.md` — retention table + "Archiving" section.
- `spdd/review/lightweight-waiver.md` — one line pointing at `spdd-archive.sh waivers`.
- `requirements/README.md` — regenerated by the hook (not hand-edited).

### Removed Files

- `scripts/archive-waiver-entries.sh` — superseded by `spdd-archive.sh waivers`.

### External Contracts

None — this is tooling; no API/schema/DB changes. `lefthook.yml` job names are unchanged.

## O — Operations

### `spdd-archive.sh check [--quiet]`

- Signature: `check [--quiet]`.
- Preconditions: run from repo root (script `cd`s there).
- Postconditions: lists archivable items; always exits 0.
- Side effects: none (read-only).
- Error modes: none (always 0); `--quiet` prints one summary line or nothing.

### `spdd-archive.sh story <n> [--force] [extra-path...]`

- Signature: `story <n> [--force] [extra-path...]`.
- Preconditions: story `n` exists, is `Done`, links a living spec (else `--force`).
- Postconditions: bundle at `spdd/archive/<story-id>/{requirements,analysis,prompt,review}/`; `## Archive` section added; links rewritten; dashboard regenerated.
- Side effects: `git mv` of tracked files; writes metadata; updates referencing `.md` files; regenerates `requirements/README.md`.
- Error modes: refuses non-Done / no-spec (exit non-zero) unless `--force`.

### `spdd-archive.sh file <path> [--superseded-by <path>]`

- Signature: `file <path> [--superseded-by <path>]`.
- Preconditions: `path` is a tracked analysis/Canvas/review file.
- Postconditions: moved to `spdd/archive/<type>/`; `archived:` + optional `superseded-by:` metadata; links rewritten.
- Side effects: `git mv`, metadata write, link rewrite.
- Error modes: refuses unknown types.

### `spdd-archive.sh waivers [--days N]`

- Signature: `waivers [--days N]`.
- Preconditions: `N`, if given, is a non-negative integer.
- Postconditions: entries older than `N` (default 30) days moved to `spdd/archive/lightweight-waiver-YYYY-MM.md`; active file keeps header + recent entries.
- Side effects: writes monthly archive; rewrites active waiver file; no duplicates on rerun.
- Error modes: rejects non-integer/negative `N` (GNU `date -d "--1 days"` would otherwise silently mean one day back).

### Link-rewrite helper (shared by all moves)

- Preconditions: a moved file's basename is known.
- Postconditions: relative links inside moved files and in every tracked `.md` mentioning the basename are recomputed; URLs, `#anchors`, root-absolute paths, and targets with spaces are left alone.
- Side effects: writes only to files that changed (`cmp -s` gate).
- Error modes: none — no-op when nothing changed.

## N — Norms

- Shell style: `#!/usr/bin/env bash`, `set -euo pipefail`, `SCRIPT_DIR`/`REPO_ROOT` prologue, `cd "$REPO_ROOT"` (matches `scripts/archive-waiver-entries.sh` and the dashboard generator).
- Repo-path references use forward slashes; paths are quoted.
- Markdown story invariants: first line is the H1 `# User Story N: <Title>`; `## Status` with exact `State:`/`Readiness:` (see `scripts/hooks/story-status-check.sh`).
- Dashboard output is prettier-formatted at the end (`pnpm exec prettier --write`), matching the current generator.
- Metadata lines use lowercase keys (`archived:`, `story:`, `superseded-by:`) in a `## Archive` section, matching the existing `Archived:`/`Superseded-By:` front-matter spelling from `docs/spdd-workflow-reference.md` (lowercased for the section form).

## S — Safeguards

### Tests (scratch worktree)

- Create a scratch worktree (`git worktree add`), seed Done/non-Done stories, analyses, Canvases, reviews, and cross-linking `.md` files; run each subcommand and assert.
- Assertions: bundle placement, `## Archive` metadata, inbound/outbound link rewrites, no unrelated diffs (`git diff --cached --name-only`), rerun is a no-op, `--days` rejection, dashboard Archived section + footer counts, git-ignored story skipped.
- Link checker pass after `story` (no new broken relative links).

### Static / Lint Rules

- `shellcheck` the new scripts if available; otherwise `bash -n` syntax check.
- Prettier formatting of the dashboard stays green.

### Observability

- Scripts echo a `[spdd-archive] <subcommand> …` line per action (matches the existing `[archive-waiver]` prefix) so a pre-commit `check --quiet` is greppable.

### Rollback Plan

- `git revert` the PR; every move is a reversible `git mv`, and the dashboard is regenerated deterministically from the story files.

## Consistency Findings

- The "living spec for the workflow" referenced in GH-8 does not exist in `specs/` (no SPDD-workflow spec is present), so that doc step is skipped and noted in `docs/spdd-workflow-reference.md`.
- The pilot-repo `spdd-archive.sh` is not available on this machine; the port is written from GH-8's spec. Exact `check` output wording is inferred — to be finalized during implementation.
