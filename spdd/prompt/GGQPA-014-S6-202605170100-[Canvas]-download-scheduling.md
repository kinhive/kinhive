# REASONS Canvas — Download Scheduling (Story 14, Stage 6)

**ID:** GGQPA-014-S6  
**Story:** [User-story-14] Multi-Source Sync  
**Stage:** 6 — Download Scheduling and Prioritization  
**Status:** Active

---

## Requirements

Optimize multi-source downloads for throughput by racing multiple providers
concurrently and tracking per-provider reliability for future scheduling
decisions.

### Acceptance Criteria

1. When multiple providers are available, downloads race concurrently.
2. First successful provider wins; remaining attempts are cancelled.
3. Provider download errors do not block other concurrent attempts.
4. Per-provider download statistics are tracked for future scheduling.
5. Configurable concurrency limit prevents resource exhaustion.

---

## Environment

- **Foundation:** `multi_source_download.rs` (Stage 4) — sequential provider loop
- **Transport:** iroh-blobs `Remote::execute_get()` per connection
- **Concurrency:** tokio tasks + `tokio::select!` / `FuturesUnordered`

---

## Alternatives Considered

| Option                            | Pros                            | Cons                                  | Decision                            |
| --------------------------------- | ------------------------------- | ------------------------------------- | ----------------------------------- |
| Race all providers                | Simplest, fastest first-byte    | Wastes bandwidth                      | **Selected** (with concurrency cap) |
| Chunk-level parallel (BitTorrent) | Best throughput for large files | Complex, needs iroh-blobs chunked API | Deferred to future stage            |
| Priority queue scheduler          | Optimal resource use            | Over-engineered for current scale     | Deferred                            |

---

## Solution Design

### Concurrent Provider Racing

Replace the sequential loop in `get_bytes_multi_source` with concurrent
download attempts using `FuturesUnordered`. The first successful result wins;
remaining tasks are dropped (cancellation-safe because each task is an
independent iroh connection).

### Concurrency Limit

Default: 3 concurrent providers. Prevents resource exhaustion when many
providers are available.

### Provider Statistics

Track per-provider success/failure counts and average latency in an in-memory
structure. Used for provider ordering in future downloads (faster/more reliable
providers tried first).

---

## Norms

- Cancellation-safe: dropping a `try_download_from_provider` future drops the
  connection, which is safe.
- Statistics are in-memory only — no persistence needed.
- Concurrency limit configurable via `AppConfig`.
