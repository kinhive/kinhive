## 2026-11-12 — fix(backend): bound stream I/O and close-grace timeouts on custom ALPNs

- Scope: `packages/backend/src/protocol/entitlement_claim.rs`, `packages/backend/src/protocol/reshare_write.rs`, `packages/backend/tests/alpn_timeouts.rs`, `specs/endpoint-runtime.md`
- Why lightweight: targeted resource-bound bugfix adding `STREAM_IO_TIMEOUT` (`10 s`) and `CLOSE_GRACE` (`2 s`) plus explicit `conn.close(...)` on `/kinhive/entitlement-claim/1` and `/kinhive/reshare-write/1` so idle or stalled peers on unmanaged ALPNs cannot hold spawned accept tasks and QUIC connections open indefinitely
- Risk check: zero wire-format, HTTP API, or policy changes; legitimate single-exchange JSON requests complete in milliseconds after QUIC handshake
- Follow-up: none
