# User Story 62: SPDD Artifact Archiving and Single-Source Dashboard Cells

## Status

- State: Implemented
- Readiness: Ported and verified — `spdd-archive.sh` (check/story/file/waivers), `spdd-common.sh`, dashboard Archived section + single-sourced cells, docs. 32/32 scratch-worktree assertions green, including the link checker and a no-op rerun.
- Related: GH-8, Story 42 (lightweight-waiver-archiving), Story 28 (SPDD AI-first workflow guardrails)

## Story

As an AI-first maintainer,
I want finished SPDD artifacts — stories, analyses, Canvases and reviews — archived the same way waiver entries already are, and the requirements dashboard generated from a single source of truth for states and cell markup,
so that `requirements/`, `spdd/analysis/`, `spdd/prompt/` and `spdd/review/` stop growing monotonically and the dashboard can no longer drift out of sync with the commit hooks.

## Problem

`scripts/archive-waiver-entries.sh` keeps `spdd/review/lightweight-waiver.md` small, but nothing does the same for the other SPDD artifacts:

1. The retention table in `docs/spdd-workflow-reference.md` marks requirements, analysis and prompt files as **Permanent**, and its archive rules (move to `spdd/archive/`, add `Archived:`/`Superseded-By:`, update links) are **manual** — in practice never applied, so `requirements/`, `spdd/analysis/` and `spdd/prompt/` only grow.
2. The dashboard generator `scripts/generate-requirements-dashboard.sh` duplicates the state set and the state→badge map that `scripts/hooks/story-status-check.sh` enforces. The two must be kept in sync by hand; a new state value means editing both places and any divergence silently mislabels the backlog.
3. Dashboard cells (story link, spec link, badge) are built by copy-paste in each section, so adding an Archived section or fixing a link format means touching several sites.

The SPDD pilot in a separate work repo already solved this with a single bash/coreutils/awk/git-only `spdd-archive.sh` (four subcommands) plus two dashboard changes. This story ports that to kinhive.

## Desired Outcome

- One script, `scripts/spdd-archive.sh`, with four subcommands — `check`, `story`, `file`, `waivers` — replaces `scripts/archive-waiver-entries.sh`.
- `check` is a pre-commit nudge (always exits 0) listing what is archivable; `story` moves a whole Done-story bundle; `file` archives a single analysis/Canvas/review; `waivers` keeps today's monthly waiver archiving.
- Every move is link-safe: relative Markdown links are rewritten inside moved files and in every tracked `.md` that pointed at them, bare repo-path mentions in prose are rewritten, and the dashboard is regenerated once at the end.
- A shared `spdd-common.sh` defines the state set and the state→badge map exactly once; both `story-status-check.sh` and the dashboard generator source it.
- The dashboard gains an Archived section (title, number, status, spec link, archive date, newest first), skips git-ignored stories, and builds each cell kind in one helper.
- Docs and the retention table describe the new lifecycle: requirements/analysis/prompt live until their story is archived; `spdd/archive/` is permanent read-only history; `specs/` is never archived.

## Migration Plan

1. Add `scripts/spdd-common.sh` (sourced; state set + badge map + shared cell helpers).
2. Add `scripts/spdd-archive.sh` with `check`, `story`, `file`, `waivers`; remove `scripts/archive-waiver-entries.sh` and point its callers at `spdd-archive.sh waivers`.
3. Refactor `generate-requirements-dashboard.sh` to source `spdd-common.sh`, build cells via helpers, add the Archived section, and skip git-ignored stories.
4. Wire `scripts/hooks/advisory-spdd-lint.sh` to call `spdd-archive.sh check --quiet || true`.
5. Update `docs/spdd-workflow-reference.md` (retention table + a short "Archiving" section) and add one pointer line to `spdd/review/lightweight-waiver.md`.
6. For archived stories, store `archived:`/`superseded-by:`/`story:` as lines in a new `## Archive` section in the story file (not YAML frontmatter) — see Rationale in the analysis. No frontmatter migration of the 61 existing stories.

## Verification

- All four subcommands work as specified, exercised in a scratch worktree: moves, metadata, inbound and outbound links, a dashboard Archived section, and a rerun that is a no-op.
- After `story`, a link checker finds no new broken relative links, and `git diff --cached` shows only the moved files plus those that linked to them.
- `archive-waiver-entries.sh` is removed; its callers and docs point at `spdd-archive.sh waivers`.
- The state set and badge map are defined once (`spdd-common.sh`); deleting one definition breaks the build rather than silently diverging.
- Pre-commit passes: `story-status-check.sh`, `generate-requirements-dashboard.sh`, prettier.

## Risks

- **Link rewriting is lossy or misses a reference** — mitigate with the byte-for-byte rewrite rule (write awk output to a temp file, `cmp -s`, replace only if different) and the "only open files that need it" rule (grep for moved basenames first).
- **CRLF files silently become LF** on Git-for-Windows gawk — mitigate with `gawk -v BINMODE=3` in the port.
- **`[` `]` in story filenames** break `grep`/`case`/awk regexes — mitigate by escaping them in every pattern.
- **Dashboard regeneration stages unrelated READMEs** — mitigate with the final-newline-preserving byte-for-byte write.
- **Frontmatter migration** would churn all 61 stories for no functional gain — explicitly out of scope; `## Archive` section chosen instead.

## Out of Scope

- Moving stories to YAML frontmatter (deferred, separable cleanup).
- Archiving `specs/` files (never archived, by rule).
- Any LLM/SLM-backed semantic guardrails (Story 28 Phase 5b territory).
- A fully automated equivalence proof between code and Canvas.

## Acceptance Criteria

- [ ] `check [--quiet]`, `story <n> [--force] [extra-path...]`, `file <path> [--superseded-by <path>]`, and `waivers [--days N]` exist and behave as specified in GH-8, including the `--days` non-negative-integer rejection.
- [ ] `check` flags Done stories older than `SPDD_ARCHIVE_AFTER_DAYS` (default 30), old waiver entries, an oversized waiver log (`SPDD_WAIVER_MAX_ROWS`, default 20), and stale review files; always exits 0.
- [ ] `story` refuses a non-Done story or one with no living spec unless `--force`; moves the bundle into `spdd/archive/<story-id>/{requirements,analysis,prompt,review}/`.
- [ ] `waivers` is idempotent (rerun adds no duplicates) and writes `spdd/archive/lightweight-waiver-YYYY-MM.md`.
- [ ] Every move uses `git mv`, adds `archived:` (+ `story:`/`superseded-by:` where applicable), rewrites inbound/outbound relative links and bare repo-path prose, then regenerates the dashboard.
- [ ] `scripts/archive-waiver-entries.sh` is deleted and all references point at `spdd-archive.sh waivers`.
- [ ] Dashboard has an Archived section (newest first), skips git-ignored stories, and reports active + archived counts in the footer.
- [ ] State set and badge map live once in `spdd-common.sh`; both the hook and the generator source it.
- [ ] `docs/spdd-workflow-reference.md` retention table and a new "Archiving" section reflect the lifecycle; `spdd/review/lightweight-waiver.md` points at `spdd-archive.sh waivers`.
- [ ] Verified in a scratch worktree: moves, metadata, links, Archived section, and a no-op rerun; no new broken links; `git diff --cached` shows only intended files.
