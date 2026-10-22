# User Story 42: Lightweight Waiver Archiving

## Summary

Introduce a periodic archiving process for the `spdd/review/lightweight-waiver.md` file, which grows monotonically and currently exceeds 320 lines.

## Motivation

Every lightweight SPDD commit appends an entry to the waiver file. This file:

- Grows ~10-15 lines per entry
- Never shrinks
- Is always loaded by agent context (always staged for lightweight commits)
- Contains historical entries with no current relevance
- Makes it harder to find recent entries

## Proposal

### Archive Trigger

Archive waiver entries older than 30 days. Run manually or as a periodic maintenance task.

### Archive Format

Move old entries to `spdd/archive/lightweight-waiver-YYYY-MM.md` (monthly archives).

### Process

1. Script `scripts/archive-waiver-entries.sh`:
   - Reads `spdd/review/lightweight-waiver.md`
   - Identifies entries with dates older than 30 days
   - Moves them to `spdd/archive/lightweight-waiver-YYYY-MM.md`
   - Keeps the template header and recent entries in the active file
2. Run manually: `bash scripts/spdd-archive.sh waivers` (replaces the old script; see Story 62)
3. Optional: Add a monthly reminder or pre-push advisory when file exceeds 50 entries

### Retention

- Active file: last 30 days of entries
- Archive files: permanent (audit trail)
- Archive directory created on first archive operation

## Status

- State: Implemented
- Readiness: Done
- Note: `scripts/archive-waiver-entries.sh` was replaced by `scripts/spdd-archive.sh waivers` (Story 62).

## Acceptance Criteria

- [x] Archive script moves entries older than 30 days to monthly archive files
- [x] Active waiver file retains template header and recent entries
- [x] Archive files include front-matter with date range
- [x] No data loss — all entries preserved in either active or archive file
- [x] Script is idempotent (re-running doesn't duplicate)

## Dependencies

- None

## Effort Estimate

Small (shell script + documentation)
