# REASONS Canvas: Persistent Iroh Node Identity

## Linked Work Items

No GitHub issue — GGQPA-XXX placeholder

- User Story 64 — Persist Iroh Node Identity Across Restarts

## R — Requirements

### Goal

Persist the Iroh node `SecretKey` at `<IROH_DATA_DIR>/secret.key` and load it on every startup so the node id stays stable across restarts and upgrades.

### In Scope

- `load_or_create_secret_key` helper in `packages/backend/src/lib.rs` (next to `build_endpoint`): reads `<IROH_DATA_DIR>/secret.key` or creates it on first run.
- Key file: exactly 32 raw bytes (`SecretKey::to_bytes()` / `SecretKey::from_bytes(&[u8;32])`, iroh-base `src/key.rs`), mode 0600, atomic write (temp file in the same dir + rename).
- `build_endpoint` (Story 63 helper) passes `.secret_key(key)` to `Endpoint::builder(presets::N0)` and logs the node id (`key.public()`) at startup with `tracing::info`.
- Wrong file length ⇒ startup error (`anyhow`); never a silent regenerate.
- Tests (unit + one integration) and the one-time migration note for existing deployments.

### Out of Scope

- Key rotation UX.
- Encrypting the key at rest.
- `IROH_BIND_PORT` (Story 63).
- Docker/CI changes (Story 65).

### Acceptance Criteria

- [ ] Given no `secret.key` in the data dir, When the backend starts, Then a 32-byte key file is created with mode 0600 and the startup log's node id equals `key.public()`.
- [ ] Given an existing `secret.key`, When the backend restarts, Then the node id is identical to the previous run's.
- [ ] Given a `secret.key` whose length is not exactly 32 bytes, When the backend starts, Then startup fails with an `anyhow` error and the file is neither overwritten nor regenerated.
- [ ] Given two `create_app_with_state` calls over the same data dir, When both endpoints are built, Then `handles.endpoint.secret_key().public()` are equal; over two different data dirs they differ.
- [ ] Given a first boot after upgrade with no key file, When the backend starts, Then exactly one identity change occurs and operators are directed to re-issue tickets/entitlements referencing the old node id.
- [ ] Given the Docker deployment with the persistent volume at `/data/iroh`, When the container is recreated, Then the node id is unchanged as long as the volume survives.
- [ ] Given the new tests, When CI runs, Then spec-links, `clippy -D warnings` and `cargo fmt` checks all pass.

### Non-functional Requirements

- Performance: no measurable impact — one 32-byte file read/creation at startup only.
- Security: the key is private material; file mode 0600 (unix), atomic create avoids a torn key; a wrong-length file can never silently become a new identity.
- Observability: node id logged at startup (`tracing::info`) so operators can verify identity continuity across restarts.

## E — Entities

```mermaid
classDiagram
    class NodeIdentity {
      +SecretKey secret_key
      +string file_path
      +load_or_create(Path) SecretKey
    }
    class NodeId {
      +string value
    }
    class TicketConsumerBinding {
      +string consumer_peer_id
    }
    class TrustGrant {
      +string granter_node_id
      +string grantee_node_id
    }
    NodeIdentity "1" --> "1" NodeId : derives (key.public())
    NodeId "1" --> "*" TicketConsumerBinding : keyed by (read-only)
    NodeId "1" --> "*" TrustGrant : keyed by (read-only)
```

- **NodeIdentity** — the persisted `SecretKey` at `<IROH_DATA_DIR>/secret.key`. Purpose: durable node identity. Invariants: exactly 32 raw bytes; mode 0600; created atomically; never overwritten on load failure. Lifecycle: `Missing → Created (first boot) → Loaded (every later boot)`; `Invalid (wrong length) → startup error`. Ownership: `packages/backend/src/lib.rs` (`load_or_create_secret_key`).
- **NodeId** — `key.public()`, the derived iroh node id surfaced as `AppState.our_node_id` and via `/api/nodeInfo`. Invariant: constant for the lifetime of the key file. Ownership: iroh `Endpoint`, observed via `ServerHandles.endpoint`.
- **TicketConsumerBinding** — read-only reference: `TicketEvent::ConsumerBound { consumer_peer_id }` (`packages/backend/src/domain/ticket_reducer.rs`); records this story protects from orphaning.
- **TrustGrant** — read-only reference: `TrustGrant { granter_node_id, grantee_node_id, … }` (`packages/backend/src/domain/trust_reducer.rs`); likewise protected.

## A — Approach

### Chosen Strategy

Add a `load_or_create_secret_key` helper that owns `<IROH_DATA_DIR>/secret.key` (load 32 raw bytes via `SecretKey::from_bytes`, or generate + atomic-write on first run), and wire it into `build_endpoint` — the Story 63 helper in `packages/backend/src/lib.rs` that wraps `Endpoint::builder(presets::N0).hooks(auth_hook.clone()).bind()` — via `.secret_key(key)`, logging `key.public()` at startup with `tracing::info`. A file whose length is not exactly 32 bytes aborts startup with an `anyhow` error rather than regenerating, so identity can never change without operator action. Existing deployments change identity exactly once (first boot after upgrade), documented as a re-issue step for tickets/entitlements.

### Rejected Alternatives

- **Store the key in an existing SQLite file** (`tickets.sqlite3` / `mirror_state.sqlite3`) — couples identity to stores that can be wiped/migrated independently; no standalone backup; key material commingled with app state.
- **Deterministic key from an operator passphrase/seed** — needs operator-supplied secret, poor default UX, weakens the key via low-entropy input, and still needs storage.
- **Silent regenerate on a corrupt key file** (iroh's `unwrap_or_else(SecretKey::generate)` fallback pattern) — exactly the bug this change fixes; rejected outright.

### Migration / Rollout

No feature flag. On the first boot after upgrade no key file exists yet, so existing deployments get ONE final identity change; tickets/entitlements referencing the old node id (`consumer_peer_id`, `granter_node_id` / `grantee_node_id`) must be re-issued — documented as a one-time operator step. Data dir contents are otherwise untouched. Rollback: reverting the binary ignores `secret.key` (harmless leftover); deleting `secret.key` deliberately returns to today's fresh-identity-per-start behavior.

## S — Structure

### Module / Package Layout

- `packages/backend/src/` — backend crate; `lib.rs` owns app/endpoint construction (`create_app_with_state`, `create_app_from_endpoint`, `build_endpoint`, `run`).
- `packages/backend/tests/` — integration tests (one binary per concern, e.g. `api_node_info.rs`, `e2e_backend_multi_app.rs`).

### New Files

- `packages/backend/tests/node_identity.rs` — integration test: same-data-dir node id equality across two `create_app_with_state` calls; different data dirs ⇒ different ids (plus the `/// Spec:` doc link required by `check:spec-links`).

### Modified Files

- `packages/backend/src/lib.rs` — add `load_or_create_secret_key`; `build_endpoint` loads/creates the key, passes `.secret_key(key)` to `Endpoint::builder(presets::N0)`, logs `key.public()` at startup; unit tests for the helper in an inline `#[cfg(test)] mod tests` (the `config.rs` pattern).
- `specs/endpoint-runtime.md` — add section `§ "Node Identity Persistence"` (Story 63 adds the file; this section is the `Spec:` link target for the new tests).
- Migration note in ops/release docs — the one-time re-issue step for existing deployments.

### External Contracts

- No HTTP API changes. On-disk: new file `<IROH_DATA_DIR>/secret.key` (exactly 32 raw bytes, mode 0600). The `/api/nodeInfo` node id value becomes stable across restarts (contract shape unchanged).

## O — Operations

### `load_or_create_secret_key` — `packages/backend/src/lib.rs`

```rust
fn load_or_create_secret_key(data_dir: &Path) -> anyhow::Result<iroh::SecretKey>
```

- Preconditions: `data_dir` exists or is creatable (callers already `create_dir_all` it in `create_app_from_endpoint`).
- Postconditions: returns the `SecretKey` loaded from `<data_dir>/secret.key`, or a freshly generated key that has been saved there; on success the file holds exactly 32 raw bytes (`SecretKey::to_bytes()`).
- Side effects: on first run only, creates `<data_dir>/secret.key` atomically (temp file in the same dir + rename) with mode 0600 (unix, `#[cfg(unix)]`).
- Error modes: file exists but length ≠ 32 bytes ⇒ `anyhow` error (never regenerate, never overwrite); unreadable file or failed write/rename ⇒ `anyhow` error.

### `build_endpoint` (extended; helper owned by Story 63) — `packages/backend/src/lib.rs`

```rust
async fn build_endpoint(data_dir: &Path, auth_hook: AuthHook) -> anyhow::Result<iroh::Endpoint>
```

(Exact signature is Story 63's; this change adds only the secret-key lines below.)

- Changes: calls `load_or_create_secret_key(data_dir)?`, then `Endpoint::builder(presets::N0).secret_key(key)` … `.hooks(auth_hook).bind()`; logs the node id with `tracing::info!(node_id = %key.public().to_string(), "iroh node identity")` at startup.
- Preconditions: `data_dir` valid; `load_or_create_secret_key` succeeds.
- Postconditions: the returned endpoint's node id equals `key.public()` and is identical across restarts over the same data dir.
- Side effects: one startup log line; first-run key file creation (above).
- Error modes: any `load_or_create_secret_key` failure aborts startup (`anyhow`).

### Startup sequence

```mermaid
sequenceDiagram
    participant run as run() / create_app_with_state
    participant be as build_endpoint
    participant kid as load_or_create_secret_key
    participant fs as <IROH_DATA_DIR>/secret.key
    run->>be: build_endpoint(data_dir, auth_hook)
    be->>kid: load_or_create_secret_key(data_dir)
    alt key file exists (32 bytes)
        kid->>fs: read
        fs-->>kid: 32 raw bytes
    else missing
        kid->>fs: atomic write (temp + rename, 0600)
    else wrong length
        kid-->>be: anyhow::bail (startup fails)
    end
    kid-->>be: SecretKey
    be->>be: Endpoint::builder(presets::N0).secret_key(key)
    be->>be: tracing::info node_id = key.public()
    be-->>run: Endpoint (stable node id)
```

## N — Norms

- Error handling: constructors return `anyhow::Result` (`create_app_with_state` in `packages/backend/src/lib.rs`); the helper follows suit. Deliberate deviation from the `AppConfig::from_env` silent-fallback pattern (`packages/backend/src/config.rs`): identity corruption must fail loudly, never fall back.
- Logging/telemetry: `tracing` with startup `info` lines (see `config.log_effective()`, the `auth:` lines in `run()`); the node-id line follows that pattern.
- Testing conventions: `cargo nextest` (`pnpm test:backend`); unit tests inline `#[cfg(test)] mod tests` (pattern: `packages/backend/src/config.rs`), integration tests in `packages/backend/tests/`; every test in a backend test file carries `/// Spec: specs/<section>.md § "<heading>"` above `#[test]` (CI gate `check:spec-links`).
- Composition: endpoint construction stays centralized in `build_endpoint` / `create_app_*`; tests needing custom keys use `create_app_from_endpoint` with a pre-built `Endpoint` (documented use case in `packages/backend/src/lib.rs`).
- Formatting/lint: `cargo fmt --check`, `clippy --tests -- -D warnings`.

## S — Safeguards

### Unit Tests

`#[cfg(test)] mod tests` next to `load_or_create_secret_key` in `packages/backend/src/lib.rs`:

- creates the key file when missing (32 bytes written);
- 0600 permissions on unix (`#[cfg(unix)]`);
- second load returns an identical key (round-trip through `SecretKey::to_bytes`);
- corrupt/short file (e.g. 31 bytes, 33 bytes) returns an error and leaves the file untouched.

### Integration / Contract Tests

`packages/backend/tests/node_identity.rs` (with the `/// Spec:` doc link):

- two `create_app_with_state` calls over the same temp dir ⇒ equal `handles.endpoint.secret_key().public()` (`ServerHandles.endpoint` is public, `packages/backend/src/lib.rs` ~line 117);
- calls over two different temp dirs ⇒ different node ids;
- covers the Given/When/Then acceptance criteria for restart stability and first-run creation.

### Static / Lint Rules

- `clippy --tests -- -D warnings`, `cargo fmt --check`.
- `check:spec-links` passes for the new test file.
- Existing suite green: `cargo nextest` via `pnpm test:backend`.

### Observability

- Startup `tracing::info` line carrying the node id (`key.public()`) — the operator-facing continuity check across restarts and container recreations.

### Rollback Plan

Revert the binary: the previous behavior resumes and `secret.key` is simply ignored (no data dir cleanup required). To deliberately reset identity, delete `<IROH_DATA_DIR>/secret.key` — the documented "new identity" switch. No data migration to undo; the data dir is otherwise untouched.

## Consistency Findings

- Every entity in **E** is exercised in **O**: `NodeIdentity`/`load_or_create_secret_key` and `NodeId` directly; `TicketConsumerBinding` and `TrustGrant` are read-only references (the records the stable identity protects).
- Every file in **S (Structure)** appears in **O**: `packages/backend/src/lib.rs` (helper + `build_endpoint`), `packages/backend/tests/node_identity.rs` (test behaviors listed under Safeguards), the migration doc note is pure prose.
- Every acceptance criterion in **R** maps to a Safeguard: restart stability / first-run creation / data-dir distinctness ⇒ integration test; wrong-length error / 0600 / atomic create ⇒ unit tests; Docker volume stability ⇒ covered by the same-data-dir integration test semantics (volume == data dir) and is operationally verified in Story 65; CI gates ⇒ Static/Lint Rules.
- **Open dependency (not a contradiction):** the exact signature of Story 63's `build_endpoint` is fixed by Story 63; this Canvas specifies the secret-key additions (`.secret_key(key)` + node-id log) that must land inside it.
