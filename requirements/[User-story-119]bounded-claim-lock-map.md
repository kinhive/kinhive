# User Story 119: The per-ticket claim-lock map does not grow without bound

## Status

State: Defined
Readiness: Ready — small, self-contained change in one file, with an existing invariant (AUTH-005) to test against.
Related: AUTH-005 (claims on one issued ticket serialize), `spdd/analysis/burndown-audit-2026-10-31/[Analysis]-concurrency-readsync-and-watchers.md`.

## Story

As a maintainer of a long-running backend, I want the per-ticket claim locks to disappear once no claim uses them, so that a process that has served many tickets does not carry one mutex per ticket forever.

## Problem

`EntitlementClaimHandler` keeps `claim_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>` (`packages/backend/src/protocol/entitlement_claim.rs:103`). `claim_lock()` inserts an entry per ticket id with `entry(..).or_default()` (`:130-137`) and nothing ever removes one. The map is process-lifetime state keyed by an identifier the owner controls: every ticket that is claimed once leaves a permanent entry holding a lock nobody will take again.

The cost is small per entry and unbounded in count — a deployment that issues tickets over months accumulates one per ticket, and the map is read under the same mutex that serializes every claim, so lookup time grows with the history of the deployment rather than with concurrent claims.

## Design

Hold the entry weakly, or refcount it: the map keeps a `Weak<Mutex<()>>` and the claim task holds the `Arc` for the duration of its critical section, upgrading under the map lock and dropping the entry when the upgrade fails. The lock a claim holds is then the same object the next claim on that ticket would get, so AUTH-005 serialization is preserved while eviction is safe.

## Acceptance Criteria

- [ ] After N distinct claims complete, the map holds zero entries, or at most one per claim still in flight.
- [ ] Two concurrent claims on the same ticket still serialize, and `GrantCreated` is emitted only for the winner (AUTH-005's existing test stays green).
- [ ] A claim that acquires its lock while an eviction runs holds the same `Arc` the next claim would have received — no window where two mutexes guard one ticket.
- [ ] No lock is held across an `await` that re-enters the map.

## Dependencies

- AUTH-005 in `specs/authorization.md`; no code dependency.
