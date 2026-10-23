# Analysis: Persistent Iroh Node Identity

## Business Input

Source: authoritative design brief for change "Persistent Iroh node identity" (kinhive), cross-checked against the codebase (every claim below cites a file).

Goal (one sentence): persist the Iroh node `SecretKey` at `<IROH_DATA_DIR>/secret.key` so the node id survives restarts and upgrades, instead of a new `SecretKey`/`NodeId` being minted on every process start.

In-scope items:

- Persist the node `SecretKey` at `<IROH_DATA_DIR>/secret.key` — exactly 32 raw bytes (`SecretKey::to_bytes()` / `SecretKey::from_bytes(&[u8;32])`, iroh-base `src/key.rs`), file mode 0600, written atomically (temp file in the same dir + rename).
- On startup, `build_endpoint` (helper introduced by Story 63, in `packages/backend/src/lib.rs`) loads the key or generates and saves it on first run, then passes `.secret_key(key)` to `Endpoint::builder(presets::N0)`.
- Log the resulting node id (`key.public()`) at startup with `tracing::info` for operators.
- Wrong file length ⇒ startup error (`anyhow`); never a silent regenerate (that would silently change identity).
- Verification behavior: two `create_app_with_state` calls over the same data dir yield equal `handles.endpoint.secret_key().public()`; different data dirs yield different ids.
- Tests: unit tests for the load-or-create helper plus one integration test (see Verification).
- Migration note for existing deployments (one final identity change on the upgrade boot; re-issue tickets/entitlements).

Out-of-scope items: key rotation UX; encrypting the key at rest; `IROH_BIND_PORT` (Story 63); Docker/CI changes (Story 65).

Constraints: identity stability across restarts and container recreation as long as the volume survives; no performance impact; atomic create avoids torn writes on crash. Data dir contents otherwise untouched.

## Linked Work Items

No GitHub issue — GGQPA-XXX placeholder

- User Story 64 — Persist Iroh Node Identity Across Restarts
- Story 63 (bind port pinning) — owns the `build_endpoint` helper this change extends
- Story 65 (deployment) — owns Docker/CI rollout

## Project Fingerprint

- Stack: Rust backend (axum + Iroh/SQLite/Cedar) in `packages/backend`; TypeScript web (Ripple/TSRX) in `packages/web`; pnpm monorepo orchestrated by turbo.
- Entry points: `run()` (production server, env-driven config) and the `create_app` / `create_app_with_state` / `create_app_from_endpoint` constructors in `packages/backend/src/lib.rs`; HTTP surface under `/api/*`.
- Testing conventions: `cargo nextest` (`pnpm test:backend`); integration tests in `packages/backend/tests/*.rs`; inline `#[cfg(test)] mod tests` for unit tests (e.g. `packages/backend/src/config.rs`); backend test files carry a `/// Spec: specs/<section>.md § "<heading>"` doc link above `#[test]` (enforced by the `check:spec-links` CI gate).
- Module layout: `domain/` (event reducers), `services/`, `handlers/`, `store/` (SQLite), `sync/`, `protocol/` (iroh ALPN handlers), `fs/`.
- Persistence/integration surfaces: one data dir (`IROH_DATA_DIR`, default `<cwd>/.data/iroh`) holding `blobs/`, `docs/`, `mirror_state.sqlite3`, `tickets.sqlite3`; iroh protocols blobs/docs/gossip + custom ALPNs.

## Relevant Codebase Surface

- `packages/backend/src/lib.rs` — `create_app_with_state()` builds the endpoint via `Endpoint::builder(presets::N0).hooks(auth_hook.clone()).bind()` with no `.secret_key(...)`; `ServerHandles.endpoint` is a public field (~line 117); `AppState.our_node_id` is `endpoint.id().to_string()`; `run()` resolves `IROH_DATA_DIR` (~line 518, fallback `<cwd>/.data/iroh`); `create_app_from_endpoint` accepts a pre-built `Endpoint` "in tests to control relay mode, key pairs, etc." and rebuilds the auth whitelist via `ticket_store.rebuild_auth_whitelist_from_peer_state_cache`.
- `packages/backend/Cargo.toml` — `iroh = "=1.0.0-rc.0"` (exact pin).
- iroh crate `src/endpoint.rs` (~line 209) — `self.secret_key.unwrap_or_else(SecretKey::generate)`: the fallback that mints a fresh identity each start (external dependency source; cited from the design brief).
- `packages/backend/src/domain/ticket_reducer.rs` — `TicketEvent::ConsumerBound { consumer_peer_id: String }` binds a consumer peer to a ticket.
- `packages/backend/src/domain/trust_reducer.rs` — `TrustGrant { granter_node_id, grantee_node_id, space_id, capabilities }` and `SpaceTrustGranted/Updated/Revoked` events key trust to node ids.
- `packages/backend/src/services/trust_service.rs` — `list_discoverable` filters on `state.our_node_id`, i.e. peer relationships are keyed to our identity.
- `packages/backend/src/config.rs` — env-var config pattern (`AppConfig::from_env`, invalid values silently fall back to defaults) — reference pattern only; key loading deliberately deviates (hard error, no silent fallback).
- `packages/backend/Dockerfile` — `ENV IROH_DATA_DIR=/data/iroh`, `VOLUME ["/data/iroh"]`: the persistent volume that makes a durable identity meaningful.
- `packages/backend/tests/` — integration test layout (`e2e_backend_multi_app.rs`, `api_node_info.rs`, …).

## Domain Concepts

### Reuse

- **Data dir (`IROH_DATA_DIR`)** — `packages/backend/src/lib.rs` `run()` (~line 518); the natural home for `secret.key` alongside `blobs/`, `docs/`, the SQLite files.
- **`ServerHandles.endpoint`** — `packages/backend/src/lib.rs` (~line 117); the observable handle the verification tests read (`handles.endpoint.secret_key().public()`).
- **`AppState.our_node_id`** — string form of `endpoint.id()`; becomes stable, no code change needed at consumers.

### Extend

- **Endpoint construction** — `build_endpoint` (Story 63's extraction of the `Endpoint::builder(presets::N0)...bind()` block in `create_app_with_state()`) gains load-or-create of the persisted key, a `.secret_key(key)` call, and one `tracing::info` line for the node id. Same concept, one input added.

### Introduce

- **`load_or_create_secret_key` helper** (in `packages/backend/src/lib.rs`, next to `build_endpoint`) — purpose: the single place that owns reading/creating `<IROH_DATA_DIR>/secret.key`. No existing concept loads secret key material; iroh's `SecretKey` only offers generate/from_bytes, so persistence logic must live in this crate.

### Business Rules

- The node identity MUST NOT silently change: a `secret.key` with a length other than exactly 32 bytes is a hard `anyhow` startup error, never a regenerate.
- `secret.key` holds exactly 32 raw bytes (`SecretKey::to_bytes()`), file mode 0600, created atomically (temp file in the same dir + rename).
- Existing deployments change identity exactly once (the first boot after upgrade, when no key file exists); every later restart/container recreation keeps the identity as long as the volume survives.
- The node id (`key.public()`) is logged at startup (`tracing::info`) so operators can verify continuity.

## Strategic Approach

### Candidates

1. **Persisted raw 32-byte key file at `<IROH_DATA_DIR>/secret.key`** — `load_or_create_secret_key` inside `build_endpoint`. Changes: `packages/backend/src/lib.rs` + tests. Trade-offs: minimal, directly matches `SecretKey::from_bytes(&[u8;32])`; the key is plaintext on disk (mitigated by 0600 + it living in the already-private data dir). Effort: S.
2. **Store the key in an existing SQLite file** (`tickets.sqlite3` / `mirror_state.sqlite3`) — Trade-offs: couples identity to stores that may be wiped/migrated independently; operators cannot easily back up the identity alone; key material commingled with shareable state. Effort: M.
3. **Deterministic key derived from an operator passphrase/seed** — Trade-offs: needs operator-supplied secret (bad default UX), low-entropy input weakens the key, still needs storage for the seed. Effort: M.

### Recommendation

Candidate 1 — the persisted 32-byte key file at `<IROH_DATA_DIR>/secret.key`.

### Rationale

It is the smallest change that makes identity durable, matches iroh's own key contract (`SecretKey::to_bytes()` / `from_bytes(&[u8;32])` in iroh-base `src/key.rs`), sits in the data dir operators already persist (Dockerfile `VOLUME ["/data/iroh"]`), and is independently backup-able. The load-or-create helper is one testable unit, and the wrong-length hard error makes identity change impossible without an operator action.

## Risks & Gaps

### Technical Risks

- **Torn write on crash** — mitigated: atomic temp-file + rename in the same directory.
- **Corrupt/short key file could tempt a regenerate** — mitigated by the hard-error contract (never overwrite on load failure). UNMITIGATED residual: none if the error path is tested (it is, per Safeguards).
- **Permission bits are unix-only** — mitigate with `#[cfg(unix)]` around the 0600 enforcement/check; on non-unix the check is skipped.
- **Existing tests that construct endpoints with injected key pairs** — mitigated: `create_app_from_endpoint` keeps accepting a pre-built `Endpoint`; only `create_app_with_state`/`build_endpoint` change behavior.

### Product Risks

- **Peers must re-establish trust after the upgrade boot** — inherent to the one-time identity change; documented as a migration step (re-issue tickets/entitlements referencing the old node id).
- **`/api/nodeInfo` value changes exactly once** on upgrade — operators relying on the old id need the migration note.

### Knowledge Gaps

- The exact signature of Story 63's `build_endpoint` helper (Story 63 has not landed yet); this change only adds the secret-key load, `.secret_key(key)`, and the node-id log line to it. RESOLVED at design time: Story 63 introduces `async fn build_endpoint(auth_hook: AuthHook) -> anyhow::Result<Endpoint>` in `packages/backend/src/lib.rs`; this change extends it to `build_endpoint(data_dir: &Path, auth_hook: AuthHook)`.
- Whether the repo has a convention for naming the `/// Spec:` sections of new tests (the link format itself is known from the `check:spec-links` gate). RESOLVED at design time: the tests link to `specs/endpoint-runtime.md § "Node Identity Persistence"` (Story 63 adds that spec file for the bind-port section; this story adds the identity section).

### Open Questions

- None blocking. Resolved by the design brief: key path/format (`<IROH_DATA_DIR>/secret.key`, 32 raw bytes, 0600, atomic), error behavior (wrong length ⇒ `anyhow` startup error, never regenerate), startup logging (`tracing::info` with `key.public()`), verification probes (`handles.endpoint.secret_key().public()` equality), and scope cuts (rotation UX, encryption at rest, `IROH_BIND_PORT`, Docker/CI).

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen
- [x] Open questions resolved or explicitly deferred
