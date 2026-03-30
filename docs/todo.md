# Kinhive TODO

Last updated: 2026-03-22

## Open: Functionality

- [ ] Local-merge UI: synced peers' changes appear in the same view (overlay/merge semantics, requires UI work).

## Open: Ticket-Based Authorization Hardening

Completed in this session. See Recently Completed section below.

## Open: Tests

All core test requirements are now met.

## Doc Inconsistencies

All cleaned up. Architecture doc refined for accuracy after custom auth removal.

## Research Notes: Ticket-First Direction

- Capability decisions stay tied to `DocTicket` data and `shareJoin` import behavior.
- Strict-mode whitelist remains useful as defense-in-depth, populated from accepted tickets.
- No additional handshake protocol is planned at this time.

## Recently Completed (Session 2026-03-22)

- [x] Drop custom auth ALPN from roadmap; keep ticket-based capabilities as primary direction.
- [x] Explicit `ticket.nodes` guard: fail fast if `ticket.nodes` is empty before calling `shareJoin`.
- [x] Persist trusted peer metadata derived from accepted tickets so strict-mode restarts restore whitelist.
- [x] Add timeout wrapper to shareJoin import (10s limit) to prevent indefinite hangs.
- [x] Refine p2p-media.sharing-architecture.md doc; remove duplicates and update phase descriptions.
- [x] Backend API tests for validation and persistence behavior passing (13 tests).
- [x] Comprehensive nodeInfo tests: valid Ed25519 format, socket address validation, consistency across calls.
- [x] Share permissions model: R/O vs R/W enforcement at API layer. Added `PermissionStore` with grant/can_access methods; `shareTicket` blocks Write ticket generation if peer lacks Write capability; `shareJoin` records peer capability after successful ticket import.

