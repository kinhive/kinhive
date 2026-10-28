# User Story 86: Purge a share end-to-end

## Status

State: Defined
Readiness: Ready to take — gap reported from the two-host deployment (2026-10-28, during the
Story 85 live gate cleanup) and traced in code (`share_service::remove_share`); one product
decision pending (owner purge propagation to joiners) which does not block the joiner-side
unjoin half.

## Story

As a maintainer running Kinhive on real hosts, I want to fully purge a share — own or
joined — so that after removal the share disappears from the listing on that peer, its
materialized target directory is removed and not resurrected at startup, and no watcher,
sync, or mirror work ever resumes for it.

## Problem

Reported live on the two-host deployment on 2026-10-28 while cleaning up after the Story 85
live gate:

- **`shareRemove` only disables a share.** `POST /api/shareRemove`
  (`handlers/shares.rs::share_remove` → `services/share_service.rs::remove_share`) stops the
  watcher and read sync, revokes issued tickets and peer grants (dropping blob-auth whitelist
  entries for peers left without other grants), deregisters the blob share index and content
  providers, and records `ShareRemoved` activity. That is a disable/teardown, not a purge.
- **The share record stays listed in the UI on both peers.** Nothing removes the doc/namespace
  from `docs.list()`, so the "removed" share keeps showing up in the share list forever.
- **The joiner recreates its target directory at startup.** The materialized path is never
  deleted and is re-created by the joiner's startup/mirror path even though the share is
  supposed to be gone.
- **There is no API to purge a share.** No endpoint drops the doc/namespace, the synced blob
  data, or the materialized directory on a peer.

## Desired Outcome

- A purge/unjoin operation (API + UI affordance) that removes the share record from the
  listing of the peer it is invoked on, deletes the materialized target directory (joiner),
  and keeps it deleted across restarts.
- No watcher, live sync, mirror loop, or ticket/grant state resumes or remains for a purged
  share.
- The owner-side semantics (does an owner purge propagate a tombstone/unjoin to joiners?) are
  decided explicitly and recorded in `specs/` before implementation.

## Migration Plan

1. Decide and document purge semantics in `specs/` — joiner unjoin vs owner purge, and what
   each does to the other peer (this is the one open design decision in this card).
2. Extend the removal path: drop the doc/namespace from `docs.list()` state, delete the
   materialized directory on joiners, and clean up blob data for the space (bounded by the
   blob store guarantees).
3. Expose the purge/unjoin through the API (either a mode on `/api/shareRemove` or a dedicated
   endpoint) and surface it in the web UI with an explicit destructive-action confirmation.
4. Validate on the two-host deployment with the exact reproduction below.

## Verification

- API/integration test: create share + invite + redeem on a second peer, purge on the joiner —
  assert the share is gone from the joiner's listing and its target directory is removed; after
  a backend restart assert the directory is NOT recreated and no sync traffic for the space
  resumes.
- Owner-side variant of the same test after the semantic decision in step 1.
- Two-host live check reproducing the reported symptom (share removed but still listed, target
  directory recreated at startup) — red before the change, green after.

## Risks

- **Irreversible data destruction.** Purging deletes materialized files and blob data; the UI
  must require explicit confirmation and the API must not be callable accidentally from
  existing "remove" flows without the destructive intent.
- **Owner/joiner asymmetry.** If owner purge does not reach joiners, a joiner can stay on a
  dead space; if it does, it must not delete data on peers that still want it. This is the
  design decision that gates the owner half.
- **Re-join resurrection.** A joiner that purges while the owner still shares may re-materialize
  the space through a stale invite/redeem path — the purge must revoke local join state so this
  cannot happen silently.
- Interacts with Story 17 (backup space model), Story 24 (active peer disconnection on
  revocation) and Story 32 (space invite as user-facing primitive); keep their guarantees
  intact.

## Out of Scope

- The peer-side counter-measure (a peer choosing not to apply propagated removals or
  other destructive operations) — tracked as Story 91, analysis-only, low priority.
- The restart live-sync fix (Story 85 / PR #72) — orthogonal, already in flight.
- Conflict resolution UI (Story 16).
- Garbage collection of orphaned blobs unrelated to a purge.

## Acceptance Criteria

- [ ] Given a joined share, When the maintainer purges it on the joiner, Then the share
      disappears from the joiner's listing, its target directory is removed, and it is not
      recreated after a backend restart.
- [ ] Given an owned share, When the maintainer purges it, Then the share no longer appears in
      that peer's listing (`docs.list()` no longer reports the space) and no tickets or grants
      remain active for it.
- [ ] Given a purged share, When the backend restarts, Then no watcher, live sync, or mirror
      loop resumes for the space.
- [ ] Given a purged share, When the owner still hosts the space, Then the re-join behaviour is
      whatever the documented purge semantics prescribe — and it is covered by a test.
