# REASONS Canvas: Blob fetch reports its cause, and a failed cycle stays visible

## Linked Work Items

- Story: GH-389 — a joined Space downloads no blobs; the fetch reports a bare `Unable to download`
  and `applying-plan` never advances.
- Analysis: `spdd/analysis/GH-389-202611112030-[Analysis]-joined-space-blob-fetch-cause.md`
  (§ Strategic Approach (a) and (d) are binding for this Canvas).
- Specs touched by the implementation: `specs/sync-reconciliation.md` (§ "Multi-Source Download"
  SYNC-003 … SYNC-008, § "Conflict Recording").

## R — Requirements

### Goal

A joiner whose only path to the owner is a relay fetches its files, and a fetch that still fails
tells the operator which provider failed and how, instead of leaving the share in a phase that
never advances.

### In Scope

1. The provider loop moves into `sync::multi_source_download`: one `Remote::fetch` per trusted
   provider over the node's blob connection pool, with the outcome classified
   (`connect-timeout`, `connect`, `denied`, `rate-limited`, `provider-error`, `transfer`).
2. `PROVIDER_CONNECT_TIMEOUT_MS` (default 30 s) replaces the hardcoded 1 s dial;
   `CONTENT_FETCH_TIMEOUT_SECS` (default 600 s) bounds the whole fetch.
3. A per-blob fetch failure becomes a `content_fetch_failed` conflict against its path; the rest
   of the plan still applies.
4. A cycle that could not fetch every blob reports `phase: error` with `isError: true`; the next
   cycle's phase resets do not overwrite it, and real progress clears it.
5. A relay-only regression test (`iroh::test_utils::run_relay_server` behind the `test-utils`
   dev-dependency feature).

### Out of Scope

- Chunked or multi-provider splitting of one blob (SYNC-005 stays unmet as written).
- Any change to which providers are eligible (FETCH-001) or to the blob-auth gate.
- Retrying a failed blob within one cycle; the next cycle is the retry.
- A new API route: the existing `shareSyncProgress` and `shareConflicts` surfaces carry the state.

### Acceptance Criteria

- [x] AC1 A failed attempt names the provider and the failure class in the fetch error
      (`a_denied_fetch_names_the_provider_and_the_failure_class`,
      `an_unreachable_provider_is_reported_as_a_connect_failure`,
      `a_slow_dial_is_reported_as_a_connect_timeout`).
- [x] AC2 A blob crosses a relay-only path (`a_blob_crosses_a_relay_only_path`).
- [x] AC3 A cycle that cannot fetch one blob applies the others, records the conflict, and leaves
      the share in `error` (`a_cycle_that_cannot_fetch_a_blob_records_it_and_keeps_the_rest`).
- [x] AC4 The error survives the next cycle's phase reset and clears on real progress
      (`a_failed_cycle_stays_visible_across_retries`).

## E — Entities

```mermaid
classDiagram
    class ContentFetcher {
        pool: ConnectionPool
        connect_timeout: Duration
        fetch_from(blobs, stats, provider, hash)
    }
    class ProviderFailure {
        ConnectTimeout(Duration)
        Connect(String)
        Denied
        RateLimited
        ProviderError(u64)
        Transfer(String)
    }
    class SyncProgress {
        phase
        processed_items
        total_items
        message
        is_error
    }
    class ConflictKind {
        IncomingSharedPathBlocked
        FileSystemApplyError
        ContentFetchFailed
        Unknown
    }
    ContentFetcher --> ProviderFailure : classifies
    ContentFetcher ..> SyncProgress : failure becomes error
    ContentFetcher ..> ConflictKind : failure becomes conflict
```

`ContentFetcher` owns the pool and the dial bound. `ProviderFailure` is the classification the
caller sees. `SyncProgress.is_error` is the sticky failure flag; `ConflictKind::ContentFetchFailed`
is the per-path record.

## A — Approach

One provider attempt:

```mermaid
graph TD
    S[get_bytes_multi_source] --> L{local store hit?}
    L -->|yes| DONE[return bytes, was_remote=false]
    L -->|no| T[RegistryDiscovery.trusted_providers]
    T -->|empty| NOTRUST[fail: no trusted providers]
    T -->|n providers| P[for each provider]
    P --> C{pool.get_or_connect}
    C -->|timeout| CT[ConnectTimeout]
    C -->|other error| CE[Connect]
    C -->|connected| F[Remote.fetch whole blob]
    F -->|ok| OK[record success, return bytes]
    F -->|ERR_PERMISSION| DN[Denied]
    F -->|ERR_LIMIT| RL[RateLimited]
    F -->|ERR_INTERNAL| PE[ProviderError]
    F -->|no code| TR[Transfer]
    CT --> NEXT[record failure, next provider]
    CE --> NEXT
    DN --> NEXT
    RL --> NEXT
    PE --> NEXT
    TR --> NEXT
    NEXT -->|exhausted| FAIL[fail: every provider named with its class]
```

The pool is the same `iroh_util::connection_pool::ConnectionPool` the iroh-blobs `Downloader`
wraps, so a provider already connected for docs or gossip is reused rather than re-dialled.

The cycle:

```mermaid
graph TD
    A[plan] --> B[set_progress_unless_error: applying-plan]
    B --> C{for each action}
    C -->|fetch ok| D[queue apply]
    C -->|fetch failed| E[record content_fetch_failed conflict, drop action]
    D --> F[apply batch]
    E --> F
    F --> G{any fetch failure?}
    G -->|yes| H[set_error: N of M could not be fetched, first cause]
    G -->|no| I[set_progress: completed]
```

`set_progress_unless_error` is the piece that makes the failure visible: the loop retries every
interval, so without it the next cycle's `applying-plan` reset would replace the error before
anyone sampled it.

## S — Structure

| File                                                     | Change                                                                                   |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| `packages/backend/src/sync/multi_source_download.rs`     | `ContentFetcher`, `ProviderFailure`, per-provider loop; the `Downloader` wrapper is gone |
| `packages/backend/src/config.rs`                         | `provider_connect_timeout`, `content_fetch_timeout` and their env vars                   |
| `packages/backend/src/app_state.rs`                      | `content_downloader: Downloader` → `content_fetcher: ContentFetcher`                     |
| `packages/backend/src/startup.rs`                        | builds the fetcher                                                                       |
| `packages/backend/src/sync/progress.rs`                  | `set_progress_unless_error`                                                              |
| `packages/backend/src/services/share_service.rs`         | per-action failure → conflict; failed cycle → `error`                                    |
| `packages/backend/src/store/mirror_state/mod.rs`         | `ConflictKind::ContentFetchFailed`                                                       |
| `packages/backend/tests/common/test_download_cluster.rs` | `NodeTransport::RelayOnly`, `ingest_blob`, `grant_trust_from_absent`                     |
| `packages/backend/tests/fetch_cause_and_relay.rs`        | the fetch-cause and relay tests                                                          |
| `packages/backend/tests/mirror_cycle_fetch_failure.rs`   | the cycle-level test                                                                     |
| `packages/backend/Cargo.toml`                            | `iroh` with `test-utils` as a dev-dependency feature                                     |
| `packages/web/src/client/generated/openapi.*`            | regenerated for the new conflict kind                                                    |

## O — Operations

- `PROVIDER_CONNECT_TIMEOUT_MS` (default 30000) and `CONTENT_FETCH_TIMEOUT_SECS` (default 600)
  join the documented env table; both follow the existing silent-fallback convention.
- A failed cycle logs one `provider download failed` WARN per attempt with `class` and `error`,
  and the share's `message` names the missing count and the first cause.
- No new route, no migration, no event-shape change.

## N — Norms

- The failure class is a closed enum; a new class is a spec change with a bound test.
- A cycle never abandons the whole plan for one blob.
- A phase reset never overwrites an error that no work has answered.

## S — Safeguards

- FETCH-001 (trust filtering) and the blob-auth gate are untouched; the relay test proves the
  allowed path, and the denied test proves the refusal still reports as a refusal.
- The relay server is leaked for the test process on purpose: its drop guard would stop it while
  the cluster is still dialling.
- The new `ConflictKind` variant is additive; `from_str` still maps an unknown value to `Unknown`,
  so a row written by a newer build does not fail an older one.
