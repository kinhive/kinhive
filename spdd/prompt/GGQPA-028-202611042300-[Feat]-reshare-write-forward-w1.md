# GGQPA-028 — [Feat] Re-share write forward (W1) for Story 79

Date: 2026-11-04
State: implemented
Story: [User Story 79](https://github.com/kinhive/kinhive/issues/193)
Analysis: [GGQPA-028 analysis](../analysis/GGQPA-028-202611042300-%5BAnalysis%5D-reshare-write-forward-w1.md)

## R — Requirements

A joiner may hand a downstream peer an app-level `Write` capability for a Space
it holds only `Read` on, receive that peer's write operations, apply them as its
own local changes, and republish them into the shared namespace only when its
own access to the Space is write. No namespace secret crosses a re-share
boundary; every hop stays revocable; the owner learns nothing about downstream
participants.

## E — Entities

`EdgeCapability {Read, Write}`, `ReshareEdge`, `EdgeEvent` (`EdgeOffered`,
`EdgeBound`, `EdgeCapabilityUpdated`, `EdgeRevoked`, `DownstreamWriteApplied`,
`UpstreamWriteRepublished`), `EdgeState`, `ReshareWriteOp` / `ReshareWriteKind`,
`ReshareWriteRequest` / `ReshareWriteResponse`, `ReshareRuntime`.

## A — Approach

W1 as the owner chose it: the capability is an event-sourced edge, not an iroh
`ShareMode`. An invite offers an edge against its entitlement
(`edgeCapability`), the claim binds it to the claimant, and the write-forward
ALPN admits ops by resolving that edge from the QUIC/TLS peer id. Application
reuses the existing mirror machinery (`SafeRelativePath`, mirror state, the
per-space author) so "local change" means the same thing it means for a watcher
ingest.

## S — Structure

- `packages/backend/src/domain/edge_reducer.rs` — capability, edge, events,
  reducer, unit tests.
- `packages/backend/src/domain/events.rs`, `event_emitter.rs` — `edge:*` stream
  routing and `edge_event`.
- `packages/backend/src/store/edge_projection.rs` — on-demand fold, admission
  and entitlement lookups.
- `packages/backend/src/services/reshare_service.rs` — offer/revoke, apply,
  upstream propagation (put and delete).
- `packages/backend/src/protocol/reshare_write.rs` — ALPN handler and sender.
- `packages/backend/src/services/invite_service.rs`,
  `handlers/invites.rs`, `api_types.rs`, `domain/space_invite.rs` — the
  `edgeCapability` plumbing; the transport ticket stays Read.
- `packages/backend/src/protocol/entitlement_claim.rs` — bind the offered edge
  in the claim's event batch and echo it in the response.
- `packages/backend/src/lib.rs` — one more `.accept()`.
- `specs/authorization.md` § "Transitive Re-Share Write Forward",
  `specs/conformance-audit.md` CONFORM-001/002.
- `packages/backend/tests/reshare_write_forward.rs` — the bound scenarios.

## O — Operations

1. RED: the bound scenarios in `reshare_write_forward.rs` (a read-only joiner
   granting write, local-domain application, upstream republish with the
   re-sharer's author, denial without an edge, unregistered content, revocation
   survival across restart, read-mode tickets, default Read).
2. GREEN: edge reducer + projection, service, protocol, invite/claim plumbing.
3. Gate: `cargo fmt --check`, `clippy --tests -D warnings`,
   `pnpm test:backend`, `pnpm build:web`, `check-spec-links.sh`,
   regenerated OpenAPI pair + zod schema.

## N — Norms

The transport ticket is Read at every hop (AUTH-030); an edge is the only place
write capability is expressed (AUTH-022); admission is deny-by-default and
fail-closed (AUTH-024); upward travel is decided by the re-sharer's own per-space
author, never by an op field (AUTH-026).

## S — Safeguards

Old event logs replay unchanged (new `edge:*` streams only, `#[serde(default)]`
on the optional invite field). A read-only joiner has no per-space author, so a
downstream change cannot be published even if the gate were mis-ordered. An
unreadable edge projection denies rather than admits.
