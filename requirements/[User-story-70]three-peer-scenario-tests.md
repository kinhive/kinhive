# User Story 70: Three-peer scenario tests (transitivity, swarm download, churn)

## Status

State: Partial
Readiness: In-process three-peer scenarios ship for re-share transitivity (AC 1–4), swarm download (AC 5–6) and offline-third-peer convergence (AC 9) in `packages/backend/tests/three_peer_{transitivity,swarm,churn}.rs`. Not yet covered: corrupt-provider injection (AC 7), revoked/untrusted provider reachability (AC 8), conflicting writes (AC 10 — no write-capable join path exists) and the process-layer script (AC 11). Findings recorded below.
Related: Story 55 (multi-peer integration test harness), Story 92 (living docs conformance), SEC-004/005/006 (claim and blob authorization)

## Story

As the operator of a Kinhive deployment, I want automated scenarios that run three or more real peers at once, so that permission propagation, multi-source downloads and peer churn are proven before a release, instead of being discovered on the two production hosts.

## Problem

- Today's backend tests run at most two peers per scenario:
  - `e2e_sync.rs`, `e2e_backend_multi_app.rs`, `joiner_restart.rs` and `claim_security.rs` are owner ↔ joiner tests.
  - `multi_peer_download.rs` exercises `get_bytes_multi_source` over loopback Iroh, but it does not drive downloads through the share/claim stack.
  - `multi_source_download.rs` states explicitly that it "cannot exercise actual network downloads".
- The production deployment has only two hosts (host-a, host-b). That makes every bug that needs a third party invisible in live testing. These are three classes of bug:
  - **Transitivity of permissions.**
    - Can a peer that received access via a ticket pass that access on to a third peer?
    - Does revoking the middle peer cascade?
    - Can a read-only joiner act as a content provider for a third peer?
    - The specs (`specs/authorization.md`, `specs/ticket-lifecycle.md`) are silent on these questions.
  - **Swarm download.** One blob is fetched by a third peer from two providers at once. The cases to cover:
    - the same hash comes from both providers;
    - one provider disconnects mid-transfer;
    - one provider serves corrupt data, which BLAKE3 verification must reject without poisoning the result;
    - one provider is untrusted or revoked and must be filtered out.
  - **Churn and convergence.** Two writers edit while the third peer is offline. The cases to cover:
    - the third peer converges after it restarts;
    - conflict entries are identical on all three peers;
    - deletes propagate through an intermediary peer.

## Desired Outcome

- A reusable **N-peer harness**, with a default of 3, in two layers:
  1. **In-process layer** (CI-friendly): extends `tests/common/support.rs`. It spawns N full backends: app state, Iroh endpoint on loopback, separate temporary data and mirror roots, and the real HTTP router with test credentials.
  2. **Process layer** (local and pre-release): `scripts/e2e-peers.sh up|down|run <scenario> [--peers N]`.
     - It runs N real `kinhive` binaries on one machine, each with a separate data directory and Iroh/HTTP ports. No Docker is required, so it runs inside the agent container.
     - It drives them through the public HTTP API with the admin bearer token.
     - It uses the same binary that hot-patch deploys (static musl), so it tests exactly what ships.
- A **scenario catalog** (see Acceptance Criteria). Each scenario is bound to a spec statement, in Story 92 style. Where the spec is silent, the scenario documents current behavior first and the spec is updated to match.
- Optional **hybrid mode**: the process layer can treat host-a and host-b as peers 2 and 3, with the local node as peer 1. Its purpose is to test real NAT and IPv6 paths. It is opt-in and never part of CI.

## Migration Plan

1. Extract an `N`-peer builder from the existing two-peer helpers in `tests/common/support.rs`. The existing tests keep their API.
2. Implement the transitivity scenarios (AC 1–4). They are cheap and have the highest information value, because they settle what the specs leave open.
3. Implement the swarm-download scenarios (AC 5–8). Fault injection uses a test-only provider wrapper behind `#[cfg(test)]` or a test feature flag.
4. Implement the churn and convergence scenarios (AC 9–10).
5. Add the process-layer script and port the transitivity and swarm scenarios to it as a smoke run.
6. Update the specs:
   - add the observed transitivity rules to `specs/authorization.md` with IDs;
   - add the swarm rules to `specs/sync-reconciliation.md` § "Multi-Source Download".

## Verification

- `pnpm test:backend` runs the in-process scenarios. The CI time budget is under 60 s added in total; heavy cases are marked `#[ignore]` and run by the local CI cron.
- `scripts/e2e-peers.sh run all` passes locally against a release build.
- Every scenario carries `/// Spec: specs/<file>.md § "<heading>"` (enforced by `check:spec-links`).

## Risks

- Flakiness: timing assertions on loopback QUIC. Mitigation:
  - use event or condition waits with bounded timeouts, never sleeps;
  - give each test its own ports and data directories;
  - run nextest with retries off, so flakes stay visible.
- CI cost: three full backends per test. Mitigation: share one builder, keep the in-process scenarios small, and run large-blob and churn cases only under `--ignored`.
- Undefined semantics: transitivity results may reveal behavior the user considers wrong. Those results become findings with their own stories; the scenario stories do not silently fix them.

## Out of Scope

- Changing authorization semantics (only documenting and pinning them).
- More than one host per process-layer run beyond the opt-in hybrid mode.
- Web UI end-to-end (Playwright) scenarios.
- Performance benchmarking. Swarm tests assert correctness and provider usage, not throughput.

## Acceptance Criteria

### Transitivity of permissions

1. [x] **Re-share by a joiner.**
   - Given A owns share S and B joined S via a read ticket,
   - when B tries to issue a ticket or invite for S to C,
   - then the outcome (refused, or allowed with capabilities ≤ B's) is asserted, and `specs/authorization.md` states it with an ID.
2. [x] **Capability ceiling.**
   - Given B holds a read-only grant,
   - when C obtains access through B by any available path,
   - then C never gains write or admin capability on S.
3. [x] **Revocation cascade.**
   - Given C obtained access through B,
   - when A revokes B,
   - then C's access state after the next sweep and after a restart of each peer is asserted and documented (cascades or is independent).
4. [x] **Read-only joiner as a provider.**
   - Given B (read-only) holds blob X and C is authorized for S,
   - when C fetches X,
   - then whether B may serve X to C follows the blob-level authorization rules (SEC-005), and an unauthorized C is refused by both A and B.

Both halves of AC 5 are pinned: the content hash matches and both holders are registered as providers. The "both providers served data" half cannot hold yet — see Finding 1.

### Swarm download (same content from two peers)

5. [x] **Parallel providers.**
   - Given A and B both hold blob X of at least 32 MiB,
   - when C downloads X,
   - then the content hash matches, and the download records that both providers were queried. With chunked fetch, both providers served data.
6. [x] **Provider loss mid-transfer.**
   - Given C is downloading X from A and B,
   - when B is shut down mid-transfer,
   - then C completes from A without restarting from zero, and no partial file is left in the mirror.
7. [ ] (deferred — needs a test-only corrupt-serving provider wrapper, which is product-adjacent code this test-only card excludes) **Corrupt provider.**
   - Given B serves corrupted chunks for X (test-only wrapper),
   - when C downloads X,
   - then the corrupt data is rejected by verified streaming, C completes from A, and B is deprioritized for the rest of the transfer.
8. [ ] (deferred — the trust filter and the ungranted-peer refusal are pinned (AC 4 and `untrusted_provider_skipped_trusted_provider_succeeds`); proving B is never contacted needs a connection log) **Untrusted or revoked provider.**
   - Given B is revoked or untrusted for S,
   - when C downloads X,
   - then B is never contacted for X (asserted through the provider registry or connection log).

### Churn and convergence

9. [x] **Offline third peer.**
   - Given A and B edit, rename and delete files in S while C is stopped,
   - when C restarts,
   - then all three peers converge to an identical file tree and identical doc entries within a bounded time.
10. [ ] (deferred — no write-capable join path exists — see Findings) **Concurrent conflicting writes.**
    - Given A and B write the same path concurrently while C is online,
    - when sync settles,
    - then all three peers report the same conflict record and the same winning version.

### Harness

11. [ ] (deferred — the process layer is a separate card) Given the process layer, when `scripts/e2e-peers.sh run transitivity` runs on a machine without Docker, then it starts three release binaries on free ports, executes the scenario through the authenticated HTTP API, and tears everything down, leaving no stray processes or directories.

## Findings

Recorded while pinning the three-peer behavior; each needs its own change, and the scenario card does not fix them silently.

1. **The provider race was not the delivery path.** Blob content for a synced document entry is fetched by the iroh-docs downloader while the replica syncs, before read-sync plans any filesystem operation, so `get_bytes_multi_source` finds the blob in the local store and neither its provider race nor `DownloadStatsTracker` attribution runs on a normal share transfer. The race, trust filter and statistics stay reachable only for blobs the downloader did not stage. Resolved by Story 112: joined replicas stage only `meta:` entries and read-sync fetches content through the registry-backed downloader, so share-path transfers are attributed to the serving provider. Spec: `specs/sync-reconciliation.md` § "Multi-Source Download" (SYNC-002, SYNC-003).
2. **No chunked fetch.** A fetch is whole-blob and a single provider wins (SYNC-005), so AC 5's "with chunked fetch, both providers served data" and AC 7's deprioritize-the-corrupt-source half have no mechanism to bind to. Tracked as Stories 54 and 57.
3. **No write-capable join path.** `/api/invites/create` always mints a Read ticket and the redeem path builds a `Capability::Read` document ticket, while write access is possession of the namespace secret held only by the owner. Two writers on one Space (AC 10) cannot be staged without product work, and a third peer can never create a conflict record. Tracked as Story 79.
4. **Entitlements are single-claim.** `max_uses` defaults to one, so every additional peer needs its own ticket; re-redeeming the same invite answers 403 `ticket already claimed`. A third peer that should know two providers must join twice — once per provider — which is how the swarm scenarios obtain two grants. Tracked as Story 113.

The `AUTH-016` **Not met:** half — revocation is not transitive — is tracked as Story 114.
