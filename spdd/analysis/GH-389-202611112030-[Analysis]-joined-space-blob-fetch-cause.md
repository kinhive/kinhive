# Analysis: Why a joined Space downloads no blobs

## Status

- State: Active
- Readiness: implemented in the same change; this file records the measured causes and the
  decisions taken, so the next reader does not re-derive them from two logs.
- Source: GH-389

## Business Input

Source: GitHub issue GH-389. A joiner on a 1 GiB host redeemed an invite for a 3-file / 2 MB
Space, downloaded nothing, and reported `phase: applying-plan` with `processedItems: 0` for
minutes while the target directory stayed empty. The joiner log repeated
`multi_source_download: provider download failed hash=… provider=…` followed by
`blob download aborted hash=… error=Unable to download …`, and the owner's log carried no
`blob_auth: blob request denied` line for those hashes. The owner held the blobs and its
`sharePeers` for the Space read `connectionPath: relay`, `syncState: completed`.

Three questions had to be settled: why the fetcher reports a bare `Unable to download`, whether
the blob path works over a relay at all, and why `applying-plan` never advances or errors out.

## Linked Work Items

- GH-389 — this analysis.
- GH-383 — the joined-space sync supervisor; the relay-only connection shape this defect
  reproduces on is the same one that card measured.
- `specs/sync-reconciliation.md` § "Multi-Source Download" (SYNC-003 … SYNC-008),
  § "Sync Progress Reporting", § "Conflict Recording".

## Current behavior (verified on `origin/main` @ `c1df31c`)

| Concept                        | Location                                                           | Behavior                                                                                                                                                                                                                                     |
| ------------------------------ | ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Provider dial bound            | `packages/backend/src/sync/multi_source_download.rs:28`            | `PROVIDER_CONNECT_TIMEOUT` is **1 s**, passed to the downloader pool as `connect_timeout`. A relay handshake that takes longer fails as `ProviderFailed` before the provider answers.                                                        |
| Cause recovery                 | `multi_source_download.rs:122`                                     | `ProviderFailed` logs `provider download failed` with the provider id and records a failure in `DownloadStatsTracker`; the cause is dropped.                                                                                                 |
| Terminal error                 | `iroh-blobs-0.103.1/src/api/downloader.rs:554`                     | `execute_get` returns `anyerr!("Unable to download {}", request.hash)` after every provider failed, discarding the per-provider `_cause` it matched on.                                                                                      |
| Abort code                     | `iroh-blobs-0.103.1/src/provider/events.rs`, `protocol.rs:399-403` | A provider that refuses a request resets the stream with `ERR_PERMISSION` (1); a throttled one with `ERR_LIMIT` (2); one that cannot read the blob with `ERR_INTERNAL` (3). The client's `GetError::iroh_error_code()` reads that code back. |
| Cycle phase reset              | `packages/backend/src/services/share_service.rs:462`               | `ApplyingPlan` is set before the per-action fetch loop, on every cycle.                                                                                                                                                                      |
| First failure aborts the cycle | `share_service.rs:497`                                             | The per-action fetch propagates with `?`, so one unfetchable blob abandons the whole plan — no file of the cycle is applied.                                                                                                                 |
| Error overwritten              | `share_service.rs:818-822`                                         | The loop sets `error` after a failed cycle; the next tick's `set_progress(ApplyingPlan, …)` replaces it, so a sampler almost always sees `applying-plan` with `processedItems: 0`.                                                           |
| Relay-only endpoint            | `packages/backend/tests/common/test_download_cluster.rs`           | The cluster binds loopback sockets and dials them directly; no test exercised a path with no IP transport.                                                                                                                                   |

## Requirements

- **R1** A failed provider attempt must reach the caller with the provider's id and the class of
  its failure; the fetch error must name every provider tried.
- **R2** A provider dial must be bounded by a timeout a relay path fits, and that bound must be
  configuration, not a constant.
- **R3** The relay-only path must be proven to work locally, so a relay regression is a red test
  and not a live-host observation.
- **R4** One unfetchable blob must not abandon the rest of the plan; the files that could be
  fetched are applied.
- **R5** A cycle that could not fetch every blob must leave the share in `error` with
  `isError: true`, and the next cycle must not hide it before doing real work.
- **R6** The failure must be visible per path, so the UI can show which file is missing.

## Strategic Approach

### (a) Own the provider loop instead of driving iroh-blobs' `Downloader` — CHOSEN

`get_bytes_multi_source` now asks `RegistryDiscovery` for the trusted providers and drives one
`Remote::fetch` per provider over the node's blob connection pool. The pool is the same one the
downloader used (`iroh_util::connection_pool`), so an already-connected provider is still reused,
but the attempt's outcome is ours: `PoolConnectError::Timeout` becomes `ConnectTimeout`, a
`GetError` carrying `ERR_PERMISSION` becomes `Denied`, and so on. Every attempt is recorded in
`DownloadStatsTracker` and appended to the error the caller sees.

Why not keep the `Downloader`: it owns the provider loop, and the loop is exactly where the cause
is discarded. `DownloadProgressItem::ProviderFailed` carries only the provider id — the cause is
matched and dropped inside `execute_get` before the event is emitted — so no amount of event
handling on our side recovers it. Owning the loop is the only way to report the class.

### (b) Recover the cause from the downloader's events — rejected

`ProviderFailed` has no payload beyond the provider id and the request, and the terminal
`Error(AnyError)` is the `Unable to download` string. There is nothing to recover.

### (c) Keep the 1 s dial and retry — rejected

The failure is not transient: a relay-only provider needs a relay round trip that routinely
exceeds one second, so every retry fails the same way. The bound moves to
`PROVIDER_CONNECT_TIMEOUT_MS` (default 30 s), which a relay handshake fits and a dead provider
still fails out of well before the fetch's own `CONTENT_FETCH_TIMEOUT_SECS` bound.

### (d) Per-blob conflicts instead of aborting the cycle — CHOSEN

A fetch failure is recorded as `ConflictKind::ContentFetchFailed` against the path and the action
is dropped from the batch; the rest of the plan still applies. The cycle then reports `error`
naming the missing count and the first cause.

### Comparison

| Axis                     | (a) Own the loop          | (b) Read the events         | (c) Retry the 1 s dial |
| ------------------------ | ------------------------- | --------------------------- | ---------------------- |
| Cause reaches the caller | yes — class + provider id | no — the event has no cause | no                     |
| Relay path works         | yes — 30 s dial           | no                          | no                     |
| Pool reuse kept          | yes — same pool type      | yes                         | yes                    |
| Code owned by us         | the loop (~60 lines)      | none                        | none                   |

## Risks & Gaps

- **The relay test runs a real relay server in-process.** `iroh::test_utils::run_relay_server`
  binds loopback ports and needs the `test-utils` feature, now a dev-dependency feature. The
  server is leaked for the test process on purpose (its drop guard would stop it while the
  cluster is still dialling).
- **A `connect-timeout` can also mean a genuinely unreachable provider.** The class says the dial
  did not finish in time, not why; the provider id and the fetch error's other attempts carry the
  rest.
- **The per-path conflict is a new `ConflictKind`**, so the generated OpenAPI pair and
  `openapi.zod.mts` change with it. A client that switches exhaustively on the enum sees the new
  variant; the web client renders `kind` as text and needs no change.
- **The error is cleared only by real progress.** A share whose every blob is unfetchable stays
  in `error` across cycles, which is the intended reading — but it means the message is the
  operator's only signal that retries are still happening.

## Ready-for-Canvas Checklist

- [x] Each measured starting point in GH-389 re-verified against `origin/main` @ `c1df31c`.
- [x] Failure classes named and mapped to the wire codes that produce them.
- [x] Relay-only reproduction built locally, so the claim is a test and not a live observation.
- [x] Per-path visibility decided (new conflict kind) and the generated clients regenerated.
- [x] Bound tests named for every acceptance criterion.
