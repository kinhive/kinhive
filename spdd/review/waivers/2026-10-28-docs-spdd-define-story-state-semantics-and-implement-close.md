## 2026-10-28 — docs(spdd): define story-state semantics and implement close-out visibility

- Scope: `docs/spdd-workflow-reference.md` (state table, transitions, verification surfaces), `scripts/spdd-common.sh` (distinct badge for `Implemented`), `scripts/generate-requirements-dashboard.sh` (legend, awaiting-verification footer count), `scripts/spdd-archive.sh` (`check` reports implemented stories past the cutoff), `requirements/README.md` (regenerated).
- Why lightweight: documentation of existing semantics plus dashboard/CLI visibility; no source, test, or behavior change.
- Risk check: `bash -n` clean on all touched scripts; the dashboard regenerates (53 active, 17 awaiting verification, 30 archived); `spdd-archive.sh check` reports 0 archivable and 4 implemented awaiting close-out, matching the cards past the cutoff.
- Follow-up: close out the Implemented cards that predate this rule (13, 16, 28, 43) with measured evidence or an explicit Deferred/Blocked reason.
