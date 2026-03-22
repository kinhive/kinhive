# Kinhive TODO

Last updated: 2026-03-22

## Open: Functionality

- [ ] Share permissions model: R/O vs R/W enforcement at the API layer (beyond the ticket capability flag). Currently `shareTicket` accepts `mode` but there is no server-side enforcement per request.
- [ ] Local-merge UI: synced peers' changes appear in the same view (overlay/merge semantics, requires UI work).

## Open: Ticket-Based Authorization Hardening

Completed in this session. See Recently Completed section below.

## Open: Tests

- [ ] UI join-via-ticket (Playwright) — blocked on reliable multi-peer harness (container setup makes real peer joins flaky).
- [ ] Optional: verify `nodeInfo` returns a valid node ID and address (Playwright or direct API call).

## Doc Inconsistencies

- [ ] `docs/p2p-media.sharing-architecture.md`: refine remaining phase descriptions after custom auth removal.

## Research Notes: Ticket-First Direction

- Capability decisions stay tied to `DocTicket` data and `shareJoin` import behavior.
- Strict-mode whitelist remains useful as defense-in-depth, populated from accepted tickets.
- No additional handshake protocol is planned at this time.

## Recently Completed (Session 2026-03-22)

- [x] Drop custom auth ALPN from roadmap; keep ticket-based capabilities as primary direction.
- [x] Explicit `ticket.nodes` guard: fail fast if `ticket.nodes` is empty before calling `shareJoin`.
- [x] Persist trusted peer metadata derived from accepted tickets so strict-mode restarts restore whitelist.
- [x] Add timeout wrapper to shareJoin import (10s limit) to prevent indefinite hangs.
- [x] Backend API tests for validation and persistence behavior passing (10 tests).

