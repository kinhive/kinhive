---
description: "Use when working on Rust backend modules, API handlers, sync/reconciliation logic, SQLite persistence, or backend integration tests. Covers boundaries for fs, sync, reconciler, and mirror_state plus test strategy."
name: "Backend Guidelines"
applyTo: "packages/backend/**"
---

# Backend Guidelines

## Event Sourcing (Default Approach)

All backend state mutations MUST go through the event-sourcing pipeline:

1. **Emit domain events** via `emit_strict()` or `emit_one_strict()` — never mutate tables directly.
2. **Read from projection caches** (`ticket_state_cache`, `peer_state_cache`) — never query legacy mutable tables.
3. **Use domain reducers** (`TicketReducer`, `PeerReducer`) for state transitions — keep reducers as pure `(State, Event) → (State, Effects)` functions with no I/O.
4. **New domain areas** must follow the same pattern: define events, reducer, projection cache, and strict emission helpers.

Exceptions (not event-sourced by design):

- `joined_tickets` table (local join records — not access control state)
- `mirror_entries`, `sync_conflicts`, `read_mirror_configs` (ephemeral file sync state)
- `space_authors` table (identity mapping)
- In-memory activity events (separate observability concern)

## Boundaries

- Keep sync lifecycle and progress orchestration in src/sync.
- Keep filesystem access and watcher behavior in src/fs.
- Keep diff/reconciliation logic in src/reconciler/.
- Keep SQLite persistence and cursor paging in src/store/mirror_state/.
- Avoid cross-cutting refactors that blur these ownership lines.

## Testing Strategy

- Prefer integration-style tests with real filesystem semantics via TempDir.
- Add or update tests in packages/backend/tests when behavior crosses modules.
- Keep tests resilient to timing and peer uncertainty; avoid brittle sleeps where practical.
- When running tests, pipe output through `tee /tmp/test-output.txt` to capture results for later analysis without re-running.
- **Local development**: run unit tests (`--lib`, ~0.1s) plus only the integration test files relevant to the change. Reserve full `cargo test` for pre-commit or cross-cutting changes.
- **Pre-commit / CI**: run the full suite.

## Sync Reliability

- Preserve resumable, idempotent behavior for sync operations.
- Handle partial failures per file and continue processing where safe.
- Treat disconnects and slow peers as normal operating conditions.
- Every backoff delay — poll interval, re-dial, session rebuild, provider park — is jittered: the schedule stays deterministic, the sleep does not, so peers recovering from the same outage never retry in the same tick.

## API and Compatibility

- Preserve existing endpoint behavior unless intentionally changing contracts.
- If API behavior changes, update tests and relevant docs.

## References

- Root guidelines: .github/copilot-instructions.md
- Canonical formatting/linting policy: .github/instructions/agent-formatting.md
- Backend architecture: packages/backend/README.md
- Contributor conventions: docs/05-project-structure-and-guidelines.md
- Security model: spdd/analysis/03-connection-security-design.md
