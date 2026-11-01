## 2026-10-30 — feat(scripts): no archived list or counters on the requirements dashboard

- Scope: scripts/generate-requirements-dashboard.sh, requirements/README.md (regenerated), requirements/[User-story-102]drop-archived-list-from-requirements-dashboard.md (owner's pick recorded, State -> Implemented, acceptance criteria ticked), docs/spdd-workflow-reference.md, spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Tooling tweak implementing Story 102 — generator output shape only; no runtime code changes.
- Risk check: `bash -n` clean; generator exits 0 and two consecutive runs are byte-identical (no timestamp), the regenerated README carries no archived rows or counters and is prettier-canonical, `spdd-archive.sh check` reports as before.
- Follow-up: rebase on PR #99 (atomic write, same script) at merge time; Story 102 close-out to Done after master verification.
