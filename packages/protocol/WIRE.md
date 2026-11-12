# Space Protocol Wire Specification (Stub)

> Pre-release wire contract for `kinhive-protocol` (Story #374, Rung 2 stub;
> completed normatively in Rung 3 Task 8).

## ALPN

- Pre-freeze ALPN identifier: `/kinhive/space/0`
- Freeze cut (first release deployed beyond owner-operated hosts): `/kinhive/space/1`

## Framing (`FRAME-1`)

- Transport: `iroh` 1.x QUIC bidirectional streams framed via `irpc` 1.x
  (varint length-prefixed `postcard`).
- **`FRAME-1` (birth-time rule):**
  - Request enums are strictly append-only; positional `postcard` discriminants
    are never reordered or reused on a given ALPN.
  - Unknown request discriminants (`DecodeFailed`) leave the QUIC connection
    open (`skip_bad_requests` semantics) and are tracked under a separate
    decode-failure budget from malformed/oversized frames and rejected
    capabilities.
  - Every stream carries its authorization proof in its first request message,
    and the capability envelope verifies that proof before any handler body runs
    or any payload byte is sent.
- Application error codes start at `16`.
