# User Story 90: Deployment hygiene: image drift and data-volume shadowing

## Status

State: Defined
Readiness: Ready to take — both findings measured live 2026-10-28 while running the Story 13 gates; ops-level fixes, no application logic required.

## Story

As a maintainer, I want the running hosts to match a pinned image digest and to keep their data
where the deployment docs say, so that live gates measure what we ship and operators can find and
back up the state.

## Problem

Measured live (2026-10-28):

- **Image drift.** A throwaway test node built from the freshly pulled `:latest` backend image
  negotiated the iroh canary relay while the hosts (deployed the same day) report the production
  relay — the registry `:latest` is not byte-identical to what the hosts run. Story 67's relay gate
  should be re-measured against a pinned image digest.
- **Data-volume shadowing.** The deployed backend persists its event store and identity
  (`tickets.sqlite3`, `mirror_state.sqlite3`, `secret.key`) in an anonymous volume that shadows the
  documented `/data/iroh` path on the named data volume — the data survives restarts but is not
  where the deployment docs tell operators to look.

## Acceptance Criteria

- [ ] The hosts run a pinned image digest recorded in the deployment docs, and a live gate reports the digest it measured.
- [ ] The event store and identity files live in the documented path on the named volume; docs and deployment agree.
- [ ] Story 67's relay and connectionPath gates re-run green against the pinned image.
