# User Story 116: Dependabot auto-merge cannot merge past the test suite

## Status

State: Defined
Readiness: Ready — three workflow files, no application code. The grouping half of this finding already ships in #142 (`ripple`/`@ripple-ts`/`@tsrx` in one group, `iroh*` minors ignored); this card is the gate half.
Related: Story 19 (alert triage), Story 40 and Story 43 (CI cost — the cheap-PR-gate intent this must preserve), #142, `spdd/analysis/burndown-audit-2026-10-31/[Analysis]-dependency-and-upgrade-risk-plan.md`.

## Story

As a maintainer, I want a Dependabot update to merge only after the code it touches has been compiled and unit-tested, so that an auto-approved bump cannot turn master red without a person seeing it.

## Problem

On a pull request the CI workflow runs one job, and it is the cheap one: `lint-and-format` is gated on `pull_request` (`.github/workflows/ci.yml:31`), while `quality-and-unit` is explicitly skipped for PRs (`ci.yml:80`, `if: github.event_name != 'pull_request'`).

That would be harmless if nothing merged on the strength of it, but two workflows close the loop:

- `dependabot-auto-approve.yml:25-28` labels every semver-patch and semver-minor update `automerge`.
- `dependabot-auto-merge.yml:16-18` fires when the `CI` workflow reports `success`, then squash-merges any PR carrying that label (`:44`, `:55-59`).

So a green lint run is sufficient to merge a dependency bump. Two shapes make that unsafe here: `iroh*` is 0.x, where a Cargo _minor_ bump is a breaking change, and the `ripple` / `@ripple-ts` / `@tsrx` set is pinned in lockstep at one version, so one stray bump produces a tree upstream does not test.

## Design

Keep the cheap gate for human PRs — its budget rationale (Story 40/43) is not in question. Add a compile-and-unit-test check that runs for Dependabot PRs only (`github.actor == 'dependabot[bot]'` or the `dependabot/` head-branch prefix), and make auto-merge wait for that check by name rather than for the `CI` workflow's overall conclusion. Refuse the `automerge` label for 0.x framework packages (`iroh*`, `ripple`, `@ripple-ts/*`, `@tsrx/*`); those PRs stay open for a human even when green.

## Acceptance Criteria

- [ ] A Dependabot PR that bumps an `iroh*` crate 0.x → 0.(x+1) receives no `automerge` label.
- [ ] A Dependabot patch PR runs a compile-and-unit-test job, and auto-merge does not fire until that job reports success.
- [ ] A non-Dependabot PR still runs only `lint-and-format`, so the PR-cost intent of `6580bf6` survives.
- [ ] A labelled PR whose test job fails stays open, with the failing job named on the PR by the workflow rather than by a person noticing later.
- [ ] `ripple`, `@ripple-ts/*` and `@tsrx/*` still land in one grouped PR (#142).

## Dependencies

- #142 — the grouping and 0.x ignore rules must exist before the label refusal is written, otherwise the two edits collide in `.github/dependabot.yml`.
