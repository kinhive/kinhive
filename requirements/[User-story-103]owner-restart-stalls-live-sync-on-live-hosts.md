# User Story 103: Owner restart stalls live sync for existing shares on the live hosts

## Status

State: Done
Readiness: Live gate passed on the two-host deployment (2026-10-31, master `9303380`, deployed with `scripts/hot-patch.sh`): for a pre-restart share with a redeemed joiner, 3 of 3 owner backend restart cycles — a plain file add after each restart reached the joiner within 30 s (measured <1 s / 3.5 s / 1.8 s) with no joiner restart (container start time unchanged) and no re-join; the file added while the owner was down (`during.txt`, cycle 2) applied after the restart, and the post-restart delete tombstoned on the joiner 1.6 s after the delete. Positive log evidence: 25 `re-dialing ticket peers of a joined space without live neighbors` lines on the joiner across the restarts; negative: zero `Aborted sync of NamespaceId(..): NotFound` during the gate (the only such lines in the owner's container log are 8 historical entries from 2026-10-27/28 on long-gone namespaces, none for a gate share). In-process: fix implemented — every joined space now runs a neighbor watchdog that re-dials the ticket's peers while it has no live neighbor; the regression test `owner_restart_heals_live_sync_without_joiner_action` (owner restart on a fresh address, joiner untouched) failed before the fix with the live signature (owner doc holds the new entries, joiner doc frozen) and passes after it. Original finding: Reproduced live on the two-host deployment (master `2ba746f`, 2026-10-30, restart soak of the Night 1 live gate): after every one of 4 owner backend container restarts, files added on the owner to a pre-restart share did not reach the joiner within 240 s, while a share created after the restart synced its first file in 1.5 s in the same processes. The in-process regression tests from Story 85 (`packages/backend/tests/joiner_restart.rs`) stay green, so they do not model the live topology.

## Story

As an owner running Kinhive on real hosts,
I want live sync of my existing shares to resume on its own after my backend restarts,
so that a deploy or a host reboot never leaves joiners silently stale.

## Problem

Measured on the live hosts (owner = host-a, joiner = host-b), 3 restart cycles per role plus one
extra owner restart:

| Restart of | Cycles | Pre-restart share: add on owner reaches joiner                       | Notes                                                                                                                 |
| ---------- | ------ | -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| owner      | 4      | 0 of 4 within 240 s (a second, older share also 0 of 3 within 120 s) | `shareSyncProgress` on both peers reads `completed`, 0 of 0 items, `updatedAt` frozen at the last pre-restart sync    |
| joiner     | 3      | catch-up of the file written before the restart: 3 of 3 (11-31 s)    | the older stalled share received an add 3 of 3 (about 11 s); a joiner restart is the only automatic recovery observed |

- Not the Story 85 signature: zero `Aborted sync of NamespaceId(..): NotFound` lines in either
  peer's logs across all cycles. After the owner restart the owner logs `sync failed
origin=Connect(DirectJoin) err=Failed to close connection1` for a few namespaces and nothing
  for the stalled share; no further sync attempt for that namespace appears.
- A fresh share (create, invite, redeem) in the same restarted processes syncs in under 2 s, so
  transport and authorization are healthy; the stall is per-namespace live-sync state.
- Manual remedy, partial: a fresh invite redeemed into the same `rootPath` on the joiner makes
  later adds flow again (11 s), but the file added DURING the stall was still missing on the
  joiner afterwards.
- The joiner never mirrors its own writes back to the owner (read-only mirror, by design).

## Root-cause hypothesis

`share_service::resume_local_doc_syncs` re-registers every local namespace with
`doc.start_sync(Vec::new())` — no peers. The restarted owner joins each namespace's gossip topic
with nobody to dial, and the joiner, whose live connection to the old owner process died, does
not re-dial the namespace on its own. `resume_joined_doc_syncs` (the joiner side) passes the
ticket's node addresses, which is why a joiner restart heals the share. In-process tests likely
pass because both endpoints share discovery/addressing state that the live hosts do not.

## Design

- On owner startup, resume each owned namespace with the node ids of its current grantees as
  `start_sync` peers. (Already covered: iroh-docs `start_sync` merges the namespace's stored
  sync peers — the joiners it synced with — into every call, by node id; no extra code.)
- Joiner side: when a joined namespace has had no live neighbor for a bounded period, re-run
  `start_sync` with the stored ticket's addresses (bounded backoff), so either side heals.
  (Implemented: `join_pipeline::spawn_neighbor_watchdog`, 5 s doubling to 60 s, started at
  redeem and at startup resume.)
- Entries written during a stall must replicate once sync resumes (set reconciliation covers the
  gap; verify it live).
- Add an integration test that drops the joiner's live connection without restarting the joiner
  (owner restart with a fresh endpoint address), which the current `joiner_restart.rs` rows do
  not cover.

## Acceptance Criteria

- [x] Given a share with a redeemed joiner, When the owner backend restarts and a file is added,
      Then it reaches the joiner within 30 s without any joiner restart or re-join — on the live
      two-host deployment, 3 of 3 cycles. (In-process: met within 30 s by
      `owner_restart_heals_live_sync_without_joiner_action`. Live gate 2026-10-31, master
      `9303380`: 3 of 3 cycles within 30 s — measured <1 s / 3.5 s / 1.8 s — joiner never
      restarted or re-joined.)
- [x] Given a file added on the owner while sync was stalled, When sync resumes, Then that file
      also reaches the joiner. (`during.txt`, written while the owner was down, in the same test;
      live gate 2026-10-31: applied after the restart, cycle 2.)
- [x] Given the same scenario, When a tombstone (delete) is made after the owner restart, Then it
      applies on the joiner. (`before.txt` delete in the same test, within 30 s.; live gate
      2026-10-31: applied 1.6 s after the delete, after cycle 3.)
- [x] A regression test reproduces the stall before the fix and passes after it.
      (`packages/backend/tests/joiner_restart.rs`; before the fix: owner doc `[after, before,
during]`, joiner doc `[before]` after 30 s.)

## Dependencies

- Story 85 (restart stops live sync) — its in-process acceptance rows pass; this story covers the
  live owner-restart row that Story 85's tests do not model.
