# User Story 112: Provider attribution on the share path

## Status

State: Defined
Readiness: Blocked on a product decision — the two directions in Design differ in what the registry is worth, and the owner picks before any code moves. Measured on the Story 70 harness (PR #122).
Related: Story 70 (three-peer harness and findings), Story 54/57 (chunk-level downloads, which assume the race is the delivery path), SYNC-002/SYNC-003.

## Story

As the operator of a Kinhive deployment, I want blob transfers between peers to run through the provider path the registry describes, so that the trust filter, the multi-source race and the per-provider statistics apply to real share transfers instead of to a fallback that never fires.

## Problem

On a normal share transfer the content of a synced document entry is fetched by the iroh-docs downloader while the replica syncs, before read-sync plans any filesystem operation (`specs/sync-reconciliation.md` § "Multi-Source Download", SYNC-002). When read-sync then reads the blob, it is already in the local store, so `get_bytes_multi_source` answers from disk: the provider race, its trust filter (`can_sync_from`) and `DownloadStatsTracker` attribution never run.

Consequences, as measured on the three-peer scenarios:

- Nothing on the share path can attribute bytes to a provider, so a slow or hostile provider cannot be identified or deprioritized.
- The registry repopulation, the concurrency bound (`MAX_CONCURRENT_DOWNLOADS`) and the trust filter are exercised only when the downloader failed to stage the blob — a state the tests have to construct, not one production reaches.
- Story 54 (chunk-level parallel downloads) assumes `get_bytes_multi_source` is the delivery path; if it is not, that story optimizes dead weight.

## Design

Two directions; the owner picks one.

1. **Make the registry race authoritative.** Scope the iroh-docs downloader policy for share-path documents so it does not pre-stage content, and let read-sync fetch through `get_bytes_multi_source`. This keeps the trust filter and attribution, and gives Story 54 something to optimize. Costs: first-byte latency moves to the read-sync cycle, the filesystem plan has to tolerate a missing blob, and the docs layer must not treat the absent content as a broken replica.
2. **Retire the multi-source machinery on the share path.** Accept the downloader as the delivery path, drop the attribution expectations and delete `get_bytes_multi_source` from the share flow where it is unreachable, keeping SYNC-003 only for whatever path still calls it. Cheaper, removes dead code, but gives up per-provider attribution and the registry-enforced trust filter, and Story 54/57 are then closed as not applicable.

## Acceptance Criteria

- [ ] The chosen direction is recorded in `specs/sync-reconciliation.md` § "Multi-Source Download" (SYNC-002, SYNC-003), replacing the current "downloader wins, race is fallback" statement.
- [ ] A three-peer transfer either attributes bytes to named providers or the spec states that attribution is not a property of the share path.
- [ ] Story 54 and Story 57 are re-scoped or closed according to the decision.
- [ ] `third_peer_downloads_from_two_registered_providers` asserts the chosen contract, not the current fallback.

## Spec

Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-002, SYNC-003)

## Dependencies

- Story 70 — the harness and the measurement (`packages/backend/tests/three_peer_swarm.rs`).
- Owner decision on the direction above.
