# Space Protocol Wire Specification

> Pre-release wire contract for `kinhive-protocol` (Story #374). Concrete `SpaceRequest` enum variants wait on Story #374 Open Question 1 so positional discriminant `0` on `/kinhive/space/0` is not burned prematurely.

## Profiles

One protocol in three parts; a conformance claim names the parts it covers.

- **CORE** — the ciphertext plane every profile imports: blobs and manifest pages, the hash-is-capability fetch test, key derivation, the dedup domain inside a Space, verification against a root, and polite refusal.
- **OWNED** — authority over a mutable Space: head chain and term certificates, grants and their refresh, epochs and key release, the deny hint, purge, write sequencing.
- **FROZEN** — publication once: a genesis root that is the whole history, termless receipts, coverage signalling. No heads, no terms, no epochs, no deny list, no purge.

An implementation may ship CORE plus either profile and still interoperate on the ciphertext plane. A Space's kind is carried in the artefact a peer accepts — never inferred from behaviour — so a client never has to guess what it joined.

## 1. ALPN Identifiers and Wire Freeze Policy

- **Pre-freeze ALPN:** `/kinhive/space/0` (`SPACE_ALPN`). Used while iterating across owner-operated hosts (`host-a`, `host-b`) through R5 Phases 2–4.
- **Frozen v1 ALPN:** `/kinhive/space/1`. Cut at the first release deployed beyond owner-operated hosts, starting with a clean `0`-indexed request enum.
- A wire compatibility commitment applies to the ALPN major version, separate from `kinhive-protocol`'s Rust crate version (`0.0.0`, `publish = false`).

## 2. Transport and Frame Layout (`irpc 1.x`)

- **Transport:** `iroh` 1.x QUIC connections, authenticated by peer TLS `EndpointId` (`iroh::PublicKey`).
- **Stream mapping:** One QUIC bidirectional stream pair (`SendStream`, `RecvStream`) per request.
  - Unary `rpc`: client writes one framed request and finishes its send stream; server writes one framed `oneshot` response and finishes its send stream.
  - `server_streaming`: client writes one framed request; server writes zero or more framed `mpsc` items, each terminated by `irpc` 1.x's cancellation marker byte (`0` = committed message, non-zero = cancelled message dropped by the receiver without tearing down the stream).
- **Encoding:** `postcard` 1.x (`alloc` + `use-std`), preceded by a `postcard` unsigned varint byte-length prefix.
- **Maximum frame size:** `irpc::rpc::MAX_MESSAGE_SIZE` = `16 MiB` (`16,777,216` bytes) per request frame and per channel message in either direction.

## 3. Unauthenticated Memory Bounds and Deserializer Hardening

`irpc::rpc::read_request_raw` validates the varint length prefix against `MAX_MESSAGE_SIZE` (`16 MiB`), allocates `vec![0; size]`, reads the full frame, and runs `postcard::from_bytes` before returning control to application code.

1. **Cross-connection concurrency cap (`permits × 16 MiB`):** `SpaceProtocol` acquires a permit from a single `tokio::sync::Semaphore` shared across all accepted `/kinhive/space/0` connections _before_ calling `read_request_raw` and drops that permit before spawning authorized handlers. Worst-case simultaneous unauthenticated frame buffer allocation is therefore strictly `permits × 16 MiB` (`DEFAULT_MAX_IN_FLIGHT_FRAMES = 8` → `128 MiB` simultaneous ceiling; configurable via `SpaceProtocolConfig::with_max_in_flight_frames`, e.g. `2` permits = `32 MiB` for constrained `64 MiB`/`128 MiB` memory tiers). Connections with zero active handlers that open no stream within `idle_timeout` (`10 s` default) are closed with `ERR_IDLE_TIMEOUT` (`19`) so idle peers cannot hold permits indefinitely.
2. **Inner amplification cap (`BoundedBytes` / `BoundedVec`):** Every variable-length field in outer request and capability structs uses `BoundedBytes<const MAX: usize>` or `BoundedVec<T, const MAX: usize>`, whose `serde::Deserialize` visitors reject length prefixes above `MAX` before allocating beyond `MAX` (`53 ns` rejection at the `16 MiB` frame cap).

## 4. `FRAME-1` Evolution Rule and Strike Budgets

**`FRAME-1` (normative from birth):**

1. **Append-only request enums:** `postcard` enum discriminants are positional varints (`0, 1, 2, ...`). Existing variants MUST NEVER be reordered or have their discriminant reused on a given ALPN; retired variants remain reserved tombstones until the next ALPN major cut.
2. **Unknown-discriminant tolerance (`skip_bad_requests` semantics):** When a newer client sends an appended variant discriminant unknown to an older server, `read_request_raw` returns `ReadRequestError::DecodeFailed` and resets only that request stream (`ErrorCode::RequestDecodeFailed`) while leaving the QUIC connection open.
3. **Split per-connection `StrikeBudget`:** Because `irpc::rpc::Handler::skip_bad_requests(true)` exposes no abuse counter, `SpaceProtocol` maintains two per-connection counters:
   - **Hard strikes (`max_strikes`, default `5`):** incremented on `ReadRequestError::MaxSizeExceeded`, `ReadRequestError::Malformed`, and rejected capabilities. Reaching `max_strikes` closes the connection with `ERR_STRIKE_LIMIT` (`17`).
   - **Decode failures (`max_decode_failures`, default `64`):** incremented on `ReadRequestError::DecodeFailed` so `FRAME-1` forward-compatible probes do not trip `max_strikes`, while sustained undecodable garbage still closes the connection with `ERR_DECODE_LIMIT` (`18`).

```mermaid
sequenceDiagram
    participant C as Client (host-a)
    participant S as SpaceProtocol accept loop (host-b)
    participant D as SpaceRequestDispatcher / CapabilityVerifier
    participant H as Spawned request handler

    C->>S: Open QUIC stream on /kinhive/space/0
    S->>S: Acquire shared frame semaphore permit
    S->>S: read_request_raw (varint <= 16 MiB + bounded postcard decode)
    alt MaxSizeExceeded or Malformed
        S->>S: Release permit + record hard strike
        S-->>C: Stream reset (connection closed with 17 at max_strikes)
    else DecodeFailed (unknown FRAME-1 tag or bounded-field reject)
        S->>S: Release permit + record decode failure
        S-->>C: Stream reset (connection stays open below max_decode_failures, closes with 18 at limit)
    else Frame decoded
        S->>D: authorize(&request, &tls_peer_id)
        alt Rejected capability
            D-->>S: Err(CapabilityError)
            S->>S: Release permit + reset stream with 16 + record hard strike
            S-->>C: Stream reset 16 (connection closed with 17 at max_strikes)
        else Verified
            D-->>S: Ok(Verified)
            S->>S: Release permit
            S->>H: Spawn dispatch(Verified, peer, message)
            H-->>C: Response / streaming frames
        end
    end
```

## 5. Proof-in-First-Request Rule (`AUTH-044`)

- Every stream on `/kinhive/space/0` carries its authorization proof in its first request message (`Capability`: wire version, `SpaceId`, 32-byte holder `EndpointId`, `SpaceCapability`, `capability_id`, optional Unix expiry, and `BoundedBytes<512>` proof).
- `SpaceProtocol` invokes `SpaceRequestDispatcher::authorize` before calling `RemoteService::with_remote_channels` or spawning any handler. No head, manifest page, or payload byte is transmitted before verification succeeds.
- Note on observability: `irpc::rpc::read_request_raw` drops `irpc` client span context propagation and creates no automatic request span.

## 6. Application Error Codes

`irpc` reserves stream and connection error codes `0..=15`. Space protocol application error codes start at `16`:

| Code | Constant           | Meaning                                                                  |
| ---- | ------------------ | ------------------------------------------------------------------------ |
| `16` | `ERR_UNAUTHORIZED` | Stream reset: first-message capability or proof rejected before dispatch |
| `17` | `ERR_STRIKE_LIMIT` | Connection close: peer exhausted `StrikeBudget::max_strikes`             |
| `18` | `ERR_DECODE_LIMIT` | Connection close: peer exhausted `StrikeBudget::max_decode_failures`     |
| `19` | `ERR_IDLE_TIMEOUT` | Connection close: idle connection with zero active handlers timed out    |
