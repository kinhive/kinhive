# Ticket Reuse Policy Planning

## Context
- Current ticket behavior does not expose a reusable-policy contract by mode (Read/Write) with configurable single-use, always-reusable, or time-window reuse.
- Product requirement: make ticket reuse configurable per ticket mode and enforce consistently across API, persistence, and join flows.

## Phase 1: Requirements And API Contract
- [ ] Define policy model: single-use, always-reusable, reusable-until timestamp or duration window.
- [ ] Decide if policy applies per issued ticket only, or via defaults per share and per mode.
- [ ] Design API request/response fields for ticket issue and ticket metadata endpoints.
- [ ] Define backward-compatible defaults for existing callers and old stored tickets.

## Phase 2: Persistence And Domain Rules
- [ ] Extend ticket persistence schema for reuse policy and enforcement state.
- [ ] Specify join-time validation rules for Read and Write tickets under each policy.
- [ ] Add deterministic revocation/expiry interactions for reused tickets.
- [ ] Define migration behavior for existing rows/data.

## Phase 3: Backend Implementation Plan
- [ ] Implement policy validation in ticket issue and join handlers.
- [ ] Ensure policy checks are centralized and covered by integration tests.
- [ ] Add observability/activity events for rejected joins due to reuse policy.
- [ ] Verify policy enforcement under multi-peer concurrency scenarios.

## Phase 4: Frontend And UX Plan
- [ ] Add issue-ticket UI controls for reuse policy selection.
- [ ] Show policy details in issued ticket listings.
- [ ] Add clear user-facing reasons for rejected ticket joins.

## Phase 5: Testing And Documentation
- [ ] Add backend tests for all policy modes with read/write tickets.
- [ ] Add frontend unit/integration tests for policy controls and displays.
- [ ] Add e2e scenarios for single-use consumed tickets and time-window reuse.
- [ ] Update README/docs API examples and operator guidance.

## Acceptance Criteria
- [ ] Read and Write tickets support configurable reuse policy.
- [ ] Single-use tickets are consumed exactly once.
- [ ] Time-window reusable tickets stop working after window expiration.
- [ ] Always-reusable tickets behave consistently until revoked/expired.
- [ ] API contract, tests, and docs are updated together.
