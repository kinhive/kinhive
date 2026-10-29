# User Story 99: Content availability when the origin peer departs (provider persistence and retention)

## Status

State: Draft
Readiness: Outline only — the availability vs purge/retention tension is the main open design question; needs owner prioritization, then analysis alongside Stories 86 and 91.
Origin: Proposed 2026-10-29 from a cross-project comparison (Chorrent, ringdrop) against Kinhive; Draft — awaiting owner prioritization.

## Story

As a member of a Space shared among several peers,
I want to fetch content from other members that hold a complete copy when the original sharer is offline,
so that a Space keeps working after the origin peer leaves.

## Problem

- Provider knowledge is session-scoped today:
  - `ContentProviderRegistry` is in-memory (HashMap + RwLock), "Rebuilt from grant + manifest
    data on each sync cycle. No persistence needed".
  - `/kinhive/content-announce/1` sends fire-and-forget batches only to currently connected
    peers after remote downloads (`services/share_service.rs`).
  - `remove_provider` drops a peer from the registry when it goes away.
- A third peer that joins while the owner is offline may find no live provider, even though
  complete copies exist on other joiners.
- Story 70 asks "Can a read-only joiner act as a content provider for a third peer?" — the
  specs (`specs/authorization.md`, `specs/ticket-lifecycle.md`) are silent.
- There is no explicit retention intent: a peer cannot say "keep a complete copy of this Space
  and keep serving it".

Origin idea: Chorrent's core property — every downloader becomes a seeder, so a share keeps
working after the first sharer leaves the swarm.

## Approach (outline)

1. **Persist provider knowledge** and re-announce on startup and reconnect, so provider state
   survives restarts on both sides.
2. **Retention intent per Space** on the peer side ("keep a complete copy, keep serving it"),
   coordinated with Story 85 (live sync resumes for existing shares after restart).
3. **Provider hints in invites (optional).** `SpaceInvite.source_nodes` already carries
   `{ node_id, relay_url? }`; additional providers could be listed there.
4. **Purge and consent.** Retained copies must **never** re-advertise purged hashes (Story 86),
   and retention must respect the consent model for destructive operations (Story 91).
5. **Spec updates.** Normative IDs with bound tests in `specs/authorization.md` (who may serve
   whom) and `specs/sync-reconciliation.md` § Content Provider Registry (persistence, re-announce).

```mermaid
sequenceDiagram
    participant A as Owner host-a
    participant B as Joiner host-b
    participant C as New peer host-c
    A->>B: sync Space content
    B->>B: persist provider state and retention intent
    B->>A: announce available hashes
    Note over A: owner goes offline
    C->>B: request blob for Space
    B->>B: check blob authorization for C
    alt C authorized and hash not purged
        B-->>C: serve blob
    else not authorized or hash purged
        B-->>C: deny
    end
```

## Acceptance Criteria

Using the Story 70 three-peer harness:

- [ ] Given owner A offline and joiner B holding a complete copy, When authorized peer C fetches a blob of the Space, Then C receives it from B.
- [ ] Given B announced its hashes, When B restarts, Then its provider state is restored and re-announced without a full re-sync.
- [ ] Given a hash purged by the owner (Story 86), When any retaining peer starts or reconnects, Then that hash is never re-offered or served.
- [ ] Given B's grant is revoked, When C asks B for content, Then B no longer acts as a provider for that Space (and C stops listing B as a provider).
- [ ] Given C is not authorized for the Space, When it requests a blob from B, Then B denies it per the blob-level authorization rules.
- [ ] The answer to "can a read-only joiner act as a provider" is written into the specs with normative IDs and bound tests.

## Dependencies

- Story 14 (multi-source download — Done, archived) — provider racing that consumes this state.
- Story 70 (three-peer scenario tests — Defined) — harness for the acceptance criteria.
- Story 85 (live sync resumes after restart — Defined) — keep-syncing behavior to align with.
- Story 86 (purge a share end-to-end — Defined) — purged hashes must stay dead.
- Story 91 (peer opt-out of destructive operations — Deferred) — consent model.
- `/kinhive/content-announce/1` (shipped).

## Risks

| Risk                                                                                                                                                                                              | Mitigation                                                                                                              |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| **Availability vs purge/retention tension** — the main design risk. A peer that retains and serves copies can keep content alive that the owner wants gone; Story 91's opt-out can make it worse. | Decide the precedence rules in analysis before code; purged hashes are a hard deny for serving regardless of retention. |
| Persisted provider state goes stale (peers that left for good)                                                                                                                                    | Re-validate on reconnect; bounded age for persisted entries.                                                            |
| Read-only joiners serving content widens who sees which peer holds a Space                                                                                                                        | Serving stays gated by blob-level authorization; specs state it explicitly.                                             |
| Persistence diverges from the event-sourcing default                                                                                                                                              | Persist through domain events and projections, not a side table.                                                        |

## Open Questions

1. Should a read-only joiner serve content to third peers by default, or only with an explicit
   retention intent or owner permission?
2. Where does persisted provider state live — a projection over announce events, or derived from
   existing grant and manifest projections plus a "last seen" record?
3. How does the owner's purge reach a retaining peer that is offline at purge time, and what
   does it serve before it learns about the purge?
4. Does Story 91's opt-out (decline propagated destructive ops) let a peer keep serving purged
   content? If yes, is that acceptable, and how is it surfaced to the owner?
5. Are provider hints in invites worth the extra invite size and the metadata they reveal?

## References

- `packages/backend/src/store/content_provider_registry.rs`
- `packages/backend/src/protocol/content_announce.rs`
- `packages/backend/src/services/share_service.rs`
- `packages/backend/src/sync/multi_source_download.rs`
- `specs/sync-reconciliation.md` § Content Provider Registry
- `specs/authorization.md` § Blob-Level Authorization
- `specs/ticket-lifecycle.md` — `SpaceInvite.source_nodes`
- `requirements/[User-story-70]three-peer-scenario-tests.md`
- `requirements/[User-story-85]restart-stops-live-sync.md`
- `requirements/[User-story-86]purge-share-end-to-end.md`
- `requirements/[User-story-91]peer-opt-out-of-destructive-operations.md`
- `spdd/archive/User-story-14/requirements/[User-story-14]multi-source-sync-and-space-identity.md`
- Chorrent — every downloader becomes a seeder (origin idea)
