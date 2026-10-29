# User Story 102: Drop the Archived-Stories List from the Requirements Dashboard

## Status

State: Implemented
Readiness: Implemented per the owner's pick (2026-10-30): no table, one pointer line, no counters. Verified 2026-10-30 in the story worktree: generator exits 0, two consecutive runs are byte-identical (no timestamp), regenerated README is prettier-stable and carries no archived rows or counters, `spdd-archive.sh check` unaffected. Rebase on PR #99 (atomic write, same script) at merge time; close-out to Done after it lands on master.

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

**Owner's pick (2026-10-30):** B without counters — no `## Archived` table, one pointer line to `spdd/archive/`, and no footer counters or `last updated` stamp. Counters and the timestamp only churn the generated file and cause merge conflicts between concurrent regenerations; the metrics (active, awaiting verification) stay in the generator's log line.

### Open Questions

1. ~~Which variant — A, B or C?~~ **RESOLVED (2026-10-30):** owner picked B without counters — no table, one pointer line to `spdd/archive/`, no footer counters and no `last updated` stamp.

## Migration Plan

1. Change the generator's output section per the chosen variant — the archived scan is removed along with the table and the counters.
2. Regenerate `requirements/README.md`; pre-commit regeneration picks up the new shape automatically.
3. Update the generator's header comment and any docs that describe the `## Archived` section (`docs/spdd-workflow-reference.md`, if it mentions it).

## Verification

- Run `bash scripts/generate-requirements-dashboard.sh` and inspect the output.
- Run `bash scripts/spdd-archive.sh check` and archive a story in a scratch worktree; confirm the dashboard regenerates without error.

## Acceptance Criteria

- [x] Regenerated `requirements/README.md` contains no `## Archived` heading, table, or archived-story rows.
- [x] The board carries no counters and no `last updated` stamp; its only trailing content is a single pointer line to `spdd/archive/` (link target `../spdd/archive/` resolves).
- [x] The generator still exits 0 and sorts the Story Index as before; active/awaiting counts survive only in its log line.
- [x] Generator output is deterministic and prettier-stable: two consecutive runs are byte-identical.
- [x] `spdd-archive.sh check` / `story` / `waivers` behave exactly as before; `spdd/archive/` contents are untouched.

## Risks

- Open PR #99 ("fix(scripts): write the requirements dashboard atomically") edits the same generator script; the implementation must restack/rebase onto it.
- The counters are gone from the board entirely, so a stalled archival cron is no longer visible there; the diagnostics are `spdd-archive.sh check` and the `spdd-archival-upkeep` cron's own report.
- Docs describing the Archived section can drift if not updated in the same change.

## Out of Scope

- Changing `spdd/archive/` layout or `scripts/spdd-archive.sh`.
- An index page for archived stories elsewhere.

## Dependencies

- PR #99 (same script).
