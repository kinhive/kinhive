# Filesharing Control Plane Redesign

## Context
- The current UI still reflects a torrent-tracker style interaction model.
- Product direction is a local-first filesharing control panel for a backend running on user-owned filesystem.
- Dockerized deployments can mount multiple drives with mixed read/write capabilities.
- Ticket lifecycle and peer/session observability need first-class UX.

## Phase 1: Control Plane Shell and Core Flows
- [x] Replace top-only action bar with desktop-style control plane shell (navigation + workspace area + activity rail).
- [x] Add dedicated "Join ticket" modal flow instead of inline input-only join.
- [x] Add initial Overview / Shares / Tickets / Peers / Mounts workspace tabs.
- [x] Add Tickets workspace with issued/joined lists (frontend placeholder ledger until backend endpoints exist).
- [x] Add UX notes and inline affordances for one-time ticket and expiration policy direction.
- [x] Add regression tests for tab switching and join-ticket modal behavior.

## Phase 2: Storage and Mount Awareness
- [x] Add backend endpoint for mount discovery and read-only/read-write capability metadata.
- [x] Surface mounts in UI with RO/RW badges and path metadata.
- [x] Prevent write-ticket creation for shares backed by read-only mounts.
- [x] Add validation warnings when joining into invalid or read-only destinations.
- [x] Add integration tests for mount capability enforcement.

## Phase 3: Ticket Lifecycle Management
- [x] Add issued ticket model with single-use token, status, and expiration.
- [x] Add joined ticket model with source info, local destination, and state transitions.
- [x] Add revoke operations for unclaimed tickets without affecting claimed peers.
- [x] Add ticket cleanup job for expired unclaimed tickets.
- [x] Add tickets APIs and frontend data wiring.
- [x] Add backend and frontend tests for one-time and expiration semantics.

## Phase 4: Peer and Transfer Observability
- [ ] Add per-share peer list endpoint with direct/relay path, last seen, and transfer state.
- [ ] Add per-peer controls (disconnect/revoke scope) with confirmation UX.
- [ ] Show transfer direction and active sync state (up/down/idle/error).
- [ ] Add activity stream for share/ticket/peer lifecycle events.
- [ ] Add tests for peer status rendering and revoke behavior.

## Phase 5: Desktop-Native Readiness
- [ ] Introduce path-picker abstraction for browser and future native runtimes.
- [ ] Add keyboard-forward command palette for key actions.
- [ ] Isolate OS-dependent APIs behind adapters for future Tauri/Electron migration.
- [ ] Document desktop packaging assumptions and security model updates.

## Acceptance Criteria
- [ ] User can navigate a control-plane style UI with clear separation of shares, tickets, peers, and mounts.
- [ ] Joining via ticket is performed through a dedicated modal with destination selection and validation.
- [ ] Ticket lifecycle behaviors (single-use, expiry, revoke) are represented in API + UI.
- [ ] Mount capability constraints are enforced for write operations.
- [ ] Peer connectivity and transfer state are visible per share.
- [ ] Tests and docs are updated for all delivered phases.
