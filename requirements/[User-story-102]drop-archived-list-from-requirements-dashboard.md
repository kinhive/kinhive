# User Story 102: Drop the Archived-Stories List from the Requirements Dashboard

## Status

State: Defined
Readiness: Specified; the presentation variant (A/B/C below) is the owner's pick — Open Question 1. Implementation rebases on PR #99.

## Story

As the project owner, I want the requirements dashboard (`requirements/README.md`) to show only the live backlog, so that the main board is not padded with a long list of archived cards.

## Problem

`scripts/generate-requirements-dashboard.sh` appends an `## Archived` table listing every story under `spdd/archive/*/requirements/*.md` (30 rows today, growing weekly with the `spdd-archival-upkeep` cron) and a footer `… · N archived stories · last updated …`. The archived rows dominate the bottom of the board and carry no actionable information; archived artifacts already live in `spdd/archive/`.

## Desired Outcome

The regenerated `requirements/README.md` contains no archived-story rows. `spdd/archive/` remains the source of truth for archived artifacts; `scripts/spdd-archive.sh` is unchanged. Only the dashboard's output shape changes.

## Design

| Variant | Archived table                | Footer "N archived stories" | Pointer to `spdd/archive/` | Notes                                                                                    |
| ------- | ----------------------------- | --------------------------- | -------------------------- | ---------------------------------------------------------------------------------------- |
| A       | removed                       | removed                     | none                       | Cleanest board; archive count no longer visible anywhere without listing the directory.  |
| B       | removed                       | kept                        | one line                   | Count stays as a diagnostic for the archiving cron; pointer keeps archives discoverable. |
| C       | kept inside `<details>` block | kept                        | implicit                   | Rows still in the file (diff noise, file size); collapsed only when rendered on GitHub.  |

Recommendation: **B** — satisfies "no list on the board" while keeping the cheap count that shows whether archiving runs. The decision is the owner's.

### Open Questions

1. Which variant — A, B or C? (Recommendation: B.)

## Migration Plan

1. Change the generator's output section per the chosen variant (the archived scan may remain to compute the count for B/C, or be removed for A).
2. Regenerate `requirements/README.md`; pre-commit regeneration picks up the new shape automatically.
3. Update the generator's header comment and any docs that describe the `## Archived` section (`docs/spdd-workflow-reference.md`, if it mentions it).

## Verification

- Run `bash scripts/generate-requirements-dashboard.sh` and inspect the output.
- Run `bash scripts/spdd-archive.sh check` and archive a story in a scratch worktree; confirm the dashboard regenerates without error.

## Acceptance Criteria

- [ ] Regenerated `requirements/README.md` contains no archived-story rows (A/B: no `## Archived` heading or table; C: rows only inside a `<details>` block).
- [ ] Footer per chosen variant: A — no archived count; B/C — `N archived stories` still accurate.
- [ ] B only: a single pointer line to `spdd/archive/` is present.
- [ ] The generator still exits 0, still counts active and awaiting-verification stories correctly, and the output is prettier-stable.
- [ ] `spdd-archive.sh check` / `story` / `waivers` behave exactly as before; `spdd/archive/` contents are untouched.

## Risks

- Open PR #99 ("fix(scripts): write the requirements dashboard atomicly") edits the same generator script; the implementation must restack/rebase onto it.
- Variant A removes the only visible signal that archiving runs; a stalled archival cron becomes less noticeable.
- Docs describing the Archived section can drift if not updated in the same change.

## Out of Scope

- Changing `spdd/archive/` layout or `scripts/spdd-archive.sh`.
- An index page for archived stories elsewhere.

## Dependencies

- PR #99 (same script).
