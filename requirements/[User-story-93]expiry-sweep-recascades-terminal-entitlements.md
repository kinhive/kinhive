# User Story 93: Expiry sweep re-cascades terminal entitlements forever

## Status

State: Implemented
Readiness: Implemented 2026-10-28 on branch `fix/expiry-cascade-once` — the sweep now marks each
cascaded entitlement terminal with a `TicketEvent::EntitlementExpired` event (rebuild-safe,
AUTH-011/AUTH-012 in specs/authorization.md § "Periodic Authorization Enforcement") and the
deadline-aware wake schedule ignores spent deadlines (AUTH-013). AC1/AC2/AC4 verified by local
tests (see the criteria below); AC3 needs an hour of live activity stream after this is deployed —
awaiting verification.

## Story

As an owner watching the activity stream, I want each expired entitlement to be cascade-revoked
exactly once, so that the log and the UI show real events instead of the same expiry repeating
every ten seconds forever.

## Problem

Measured live on both hosts (2026-10-28, master@3064d55 hot-patched):

- The backend logs `expired entitlements, cascading to grants expired_count=2` every ~10 s
  indefinitely — always the same two entitlements
  (`c8c2e597-c11b-4745-8045-e7fda0ffed87`, `66a8891a-404d-4513-87e5-ec1d1f546eaa`).
  The same `expired_count=2` cadence was already visible in the 2026-10-27 logs, so this is
  continuous, not a transient after a restart.
- The web UI activity rail mirrors it: identical `Entitlement Expired … grants cascade-revoked`
  entries every ten seconds, drowning every other activity line. The pattern is visible in
  Playwright error-context snapshots from the `ui-smoke` run (the failure pages are full of it).
- The cascade work itself repeats too: grants/sync tasks/whitelist entries are re-revoked every
  sweep for entitlements that are already terminal.

Likely mechanism: the expiry projection leaves these entitlements permanently `expired` (Story 87
documents re-issued entitlements inheriting the original expiry and never leaving `expired`), so
every enforcement sweep finds them "newly expired" again and cascades again. The sweep has no
processed/terminal marker to stop re-reporting.

## Design

Mark an entitlement terminal after the cascade (or make the cascade idempotent and quiet): once
revoked-expired, later sweeps must skip it and emit nothing. If the root cause is the stuck-expired
projection from Story 87, fix that first — but the sweep must not spam even while a stale
`expired` record exists.

Implemented as the terminal marker: the cascade appends `TicketEvent::EntitlementExpired` per
swept entitlement and the projection derives `expiry_cascade_done` from that event, so the marker
survives projection rebuilds. Story 87's stuck-expired projection stays open and is now silent in
the sweep. Related loop fix bundled here: the wake schedule (`next_entitlement_expiry`) no longer
returns spent deadlines, which busy-spun the enforcement loop on claimed entitlements past their
redemption window (AUTH-013).

## Acceptance Criteria

- [x] Given an expired entitlement whose grants were cascade-revoked, When the enforcement loop runs again, Then it emits no log line and no activity event for that entitlement. (verified: `expiry_cascade_runs_once_per_entitlement`)
- [x] Given a genuinely new expiry, When the enforcement loop runs, Then exactly one cascade and one activity event are emitted. (verified: `expiry_cascade_runs_once_per_entitlement`, `claimed_entitlement_past_access_window_cascades_once`)
- [ ] Given the live activity stream over an hour, When no real events occur, Then no repeated identical `Entitlement Expired` entries appear. (pending live verification after deploy)
- [x] Rebuild-safety: the terminal marker survives a projection rebuild from the event log. (verified: `expiry_terminal_marker_survives_projection_rebuild`)
