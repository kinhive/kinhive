# Analysis: SPDD Artifact Archiving and Single-Source Dashboard Cells

| Field  | Value                                                                            |
| ------ | -------------------------------------------------------------------------------- |
| ID     | GH-8-202610221117-[Analysis]-spdd-artifact-archiving-and-single-source-dashboard |
| Story  | SPDD Artifact Archiving and Single-Source Dashboard Cells (User Story 62)        |
| Status | Analysis                                                                         |
| Author | Automation (baterja)                                                             |

## Business Input

Source: GitHub issue GH-8 (author baterja), titled "SPDD: archive finished stories, analyses, Canvases and reviews (not only waivers); single-source dashboard cells".

- **Goal** — Port a pilot-repo archiving script and two dashboard changes to kinhive so finished SPDD artifacts stop accumulating and the dashboard can't drift from the hooks.
- **In scope** — `scripts/spdd-archive.sh` (subcommands `check`, `story`, `file`, `waivers`); a sourced `spdd-common.sh` (state set + badge map + cell helpers); dashboard Archived section + git-ignore skip + single-source cells; docs/retention-table updates; removal of `scripts/archive-waiver-entries.sh`.
- **Out of scope** — frontmatter migration of stories; archiving `specs/`; LLM/SLM guardrails.
- **Linked work items** — GH-8 (this issue).
- **Constraints** — bash + coreutils + awk + git only (no new runtime deps); must run on Git-for-Windows (CRLF, `gawk -v BINMODE=3`) and on the container's GNU toolchain; idempotent; link-safe.

## Project Fingerprint

- Repo: `kinhive` (app "Kinhive"). Rust backend + TypeScript web, pnpm monorepo, turbo orchestration.
- SPDD machinery is pure shell: `scripts/hooks/*.sh`, `scripts/generate-requirements-dashboard.sh`, `scripts/archive-waiver-entries.sh`. Dashboard output is post-formatted with `pnpm exec prettier`.
- SPDD artifacts are Markdown with a fixed structure: stories in `requirements/[User-story-N]<slug>.md` (H1 title line, `## Status` with `State:`/`Readiness:`); analyses in `spdd/analysis/`; Canvases in `spdd/prompt/`; reviews in `spdd/review/`.

## Relevant Codebase Surface

- `scripts/archive-waiver-entries.sh` — existing waiver-only archiver; the `waivers` subcommand replaces it.
- `scripts/generate-requirements-dashboard.sh` — dashboard generator; owns the state→badge `case` and the cell markup.
- `scripts/hooks/story-status-check.sh` — canonical `ALLOWED_STATES`; the state set the generator must share.
- `scripts/hooks/advisory-spdd-lint.sh` — will call `spdd-archive.sh check --quiet || true`.
- `scripts/hooks/precommit-spdd-gate.sh` / `commitmsg-spdd-instruction-gate.sh` / `prepare-commit-msg-spdd-template.sh` — commit trailers enforced.
- `docs/spdd-workflow-reference.md` — "Archive Rules" (manual process), "Retention Rules" (marks requirements/analysis/prompt **Permanent**).
- `requirements/[User-story-42]lightweight-waiver-archiving.md` — the waiver story this generalizes.
- `requirements/[User-story-28]spdd-ai-first-workflow-guardrails.md` — the workflow-guardrail story this extends.
- `lefthook.yml` — pre-commit jobs that regenerate the dashboard and enforce status/state.

## Domain Concepts

### Reuse

- **Waiver archive logic** (`scripts/archive-waiver-entries.sh`) — its monthly split + idempotency + header preservation becomes the `waivers` subcommand.
- **Dashboard generation** (`scripts/generate-requirements-dashboard.sh`) — extended, not rewritten; keeps its H1-title extraction and prettier post-format.
- **State set** (`scripts/hooks/story-status-check.sh`) — becomes the single definition in `spdd-common.sh`.

### Extend

- **Archive rules** (`docs/spdd-workflow-reference.md`) — from manual prose to a scripted, tested lifecycle.
- **Retention table** — requirements/analysis/prompt move from "Permanent" to "until their story is archived".

### Introduce

- **`spdd-archive.sh`** — the four-subcommand archiver; the single entry point for SPDD archival.
- **`spdd-common.sh`** — sourced definitions: `ALLOWED_STATES`, the state→badge map, and the cell builders.
- **`## Archive` section** (story files) — where `archived:` / `superseded-by:` / `story:` metadata lines live after a `story` move.

### Business Rules

- A story is archivable only when `Done` AND it links a living spec (the `## Archive`/link convention provides that link); `--force` overrides.
- A waiver entry is archivable when older than `SPDD_ARCHIVE_AFTER_DAYS` (default 30); a waiver log is flagged when over `SPDD_WAIVER_MAX_ROWS` (default 20).
- A review file is archivable when its last commit date is before the cutoff.
- `specs/` is never archived; `spdd/template/` is never archived.
- Moves are link-safe and byte-for-byte rewrite-safe; the dashboard is regenerated once, after the moves, then prettier-formatted.

## Strategic Approach

### Candidates

1. **`## Archive` section, no frontmatter migration** (recommended) — keep stories in their current `## Status` shape; append a `## Archive` section holding `archived:`/`superseded-by:`/`story:` lines, parsed exactly like `## Status` (sed range). Lowest risk; no churn to 61 files.
2. **Migrate stories to YAML frontmatter first** — cleaner metadata edits and dashboard parsing long-term, but rewrites all 61 stories, changes every parser (`story-status-check.sh`, `generate-requirements-dashboard.sh`, H1 extraction), and turns this PR into two unrelated changes.
3. **Keep waiver-only archiving, add a separate ad-hoc script per artifact type** — matches today's pattern but leaves N scripts and N sources of truth; contradicts the issue's "single script" intent.

### Recommendation

Candidate 1. Store archive metadata in a `## Archive` section, not frontmatter. It satisfies every "Done when" criterion without the frontmatter migration, and it is trivially reversible if the frontmatter migration ever happens as its own story.

### Rationale

The issue explicitly permits either option ("Do one of these"). The `## Archive` section keeps the dashboard's sed-based parsing uniform, avoids a 61-file rewrite, and keeps this PR a single coherent change — the port itself. Frontmatter migration remains available as a separable follow-up.

## Risks & Gaps

### Technical Risks

- **Link rewriting corrupts files** — mitigated by the byte-for-byte temp-file + `cmp -s` rule and the "only open files that mention a moved basename" rule.
- **CRLF→LF drift under Git-for-Windows gawk** — mitigated by `gawk -v BINMODE=3`.
- **`[` `]` in filenames break patterns** — mitigated by escaping in every `grep`/`case`/awk regex.
- **Dashboard regeneration stages unrelated files** — mitigated by final-newline-preserving writes (emit newlines between records; add a final one only if input had one).
- **Idempotency of `waivers`** — mitigated by the entry-header existence check already present in `archive-waiver-entries.sh`.

### Product Risks

- **A false-positive archive** (story moved while still referenced) — mitigated by the `Done` + living-spec guard and `--force` being explicit.

### Knowledge Gaps

- The pilot-repo `spdd-archive.sh` source is not present on this machine (checked `<data-dir>/home`); the port is written from GH-8's spec, which is detailed enough to reproduce, but exact behaviors (e.g. `check` output format) are inferred.
- No `specs/` document covers the SPDD workflow itself, so "the living spec for the workflow (if one exists)" resolves to: none exists; skip that step and note it in docs.

### Open Questions

- Confirm the `## Archive`-section decision (vs. frontmatter migration) before implementation.
- Confirm whether `check` should also report story files whose `## Archive` section is malformed, or only the four listed conditions.

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen (`## Archive` section, single `spdd-common.sh`)
- [ ] Open questions resolved or explicitly deferred (both flagged above; recommend defaults and proceed)
