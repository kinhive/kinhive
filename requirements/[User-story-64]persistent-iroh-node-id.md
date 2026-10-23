# User Story 64: Persist Iroh Node Identity Across Restarts

## Status

- State: Implemented
- Readiness: Implemented and verified — `<IROH_DATA_DIR>/secret.key` (32 raw bytes, `0600`, atomic temp+rename) loaded-or-created by `load_or_create_secret_key`; `build_endpoint` passes `.secret_key()` and logs the node id. 4 unit + 2 integration tests green (350 passed, 7 skipped overall; clippy/fmt clean). One-time identity change on upgrade documented in Migration Plan and `specs/endpoint-runtime.md` § "Node Identity Persistence".
- Related: Story 63 (bind port pinning), Story 65 (deployment)

## Story

As a self-hosted operator running Kinhive on a VPS,
I want the backend's Iroh node identity — its `SecretKey` — persisted at `<IROH_DATA_DIR>/secret.key` and loaded on every startup,
so that my node id stays stable across restarts and upgrades and the tickets, entitlements and trust records keyed to it remain valid.

## Problem

`packages/backend/src/lib.rs` `create_app_with_state()` builds the endpoint via `Endpoint::builder(presets::N0).hooks(auth_hook.clone()).bind()` with no `.secret_key(...)`. iroh 1.0.0-rc.0 (pinned in `packages/backend/Cargo.toml`) then does `self.secret_key.unwrap_or_else(SecretKey::generate)` (iroh crate `src/endpoint.rs` ~line 209), so every process start mints a NEW `SecretKey` and thus a NEW `NodeId`.

That silently orphans everything keyed to the node id:

- ticket consumer bindings — `packages/backend/src/domain/ticket_reducer.rs` `ConsumerBound { consumer_peer_id }`;
- entitlement/trust records — `packages/backend/src/domain/trust_reducer.rs` `granter_node_id` / `grantee_node_id`;
- the auth whitelist rebuilt at startup — `ticket_store.rebuild_auth_whitelist_from_peer_state_cache` in `create_app_from_endpoint`.

This matters for self-hosted deployments (VPS with restarts/upgrades): every restart changes identity and invalidates all peer relationships.

## Desired Outcome

- The node `SecretKey` is persisted at `<IROH_DATA_DIR>/secret.key` as exactly 32 raw bytes (`SecretKey::to_bytes()` / `SecretKey::from_bytes(&[u8;32])`, iroh-base `src/key.rs`), file mode 0600, written atomically (write a temp file in the same dir + rename).
- On startup `build_endpoint` (the helper introduced by Story 63, in `packages/backend/src/lib.rs`) loads the key or generates and saves it on first run, then passes `.secret_key(key)` to `Endpoint::builder(presets::N0)`.
- The resulting node id (`key.public()`) is logged at startup (`tracing::info`) for operators.
- The data dir is `IROH_DATA_DIR` (see its handling in `run()` in `packages/backend/src/lib.rs` ~line 518; the Dockerfile sets `IROH_DATA_DIR=/data/iroh` with a persistent `VOLUME`).
- A wrong file length is a startup error (`anyhow`) — never a silent regenerate, which would silently change identity.

## Migration Plan

1. Upgrade the deployment. On the first boot after the upgrade no key file exists yet, so existing deployments get ONE final identity change.
2. Re-issue every ticket and entitlement that references the old node id (old `consumer_peer_id`, `granter_node_id` / `grantee_node_id` bindings point at the departed identity). Document this one-time step for operators.
3. All later restarts and container recreations reuse `<IROH_DATA_DIR>/secret.key`; the data dir contents are otherwise untouched.

## Verification

- Two `create_app_with_state` calls over the same data dir yield equal `handles.endpoint.secret_key().public()` (`ServerHandles.endpoint` is a public field, `packages/backend/src/lib.rs` ~line 117); different data dirs yield different ids.
- Unit tests for the load-or-create helper: creates when missing, 0600 perms on unix, second load returns an identical key, corrupt/short file errors.
- Integration test: two `create_app_with_state` calls with the same temp dir produce the same node id; a fresh dir produces a different one.
- Existing suite stays green: `cargo nextest` via `pnpm test:backend`, `clippy -D warnings`, `cargo fmt` check.

## Risks

- **Torn key file after a crash mid-write** — mitigated by the atomic temp-file + rename write (a torn file can never be observed as valid).
- **Silent regeneration on a corrupt/short file would change identity** — the contract is a hard `anyhow` startup error instead; the file is never overwritten on a load failure.
- **One-time identity change on upgrade** — unavoidable (no key exists yet); mitigated by the documented re-issue step in the Migration Plan.
- **`secret.key` is private key material inside the data dir** — mode 0600 on unix (permission bits enforced with `#[cfg(unix)]`, they do not exist on non-unix); backup/snapshot tooling must not publish the file.
- **Tests injecting their own key pairs** must keep working — `create_app_from_endpoint` continues to accept a pre-built `Endpoint` for that purpose.

## Out of Scope

- Key rotation UX.
- Encrypting the key at rest.
- `IROH_BIND_PORT` (Story 63).
- Docker/CI changes (Story 65).

## Acceptance Criteria

- [x] Given no `secret.key` in the data dir, When the backend starts, Then a 32-byte key file is created with mode 0600 and the node id logged at startup equals `key.public()`. (`load_or_create_secret_key_persists_identity`, `load_or_create_secret_key_file_is_0600`; the log line is `tracing::info!(node_id = %secret_key.public(), ...)` in `build_endpoint`.)
- [x] Given an existing `secret.key`, When the backend restarts, Then the node id is identical to the previous run's. (`node_identity_survives_restart`, `load_or_create_secret_key_persists_identity`.)
- [x] Given a `secret.key` whose length is not exactly 32 bytes, When the backend starts, Then startup fails with an error and the file is neither overwritten nor regenerated. (`load_or_create_secret_key_rejects_corrupt_file`; the error branch never writes.)
- [x] Given two `create_app_with_state` calls over the same data dir, When both endpoints are built, Then `handles.endpoint.secret_key().public()` are equal; over two different data dirs they differ. (`node_identity_survives_restart`, `distinct_data_dirs_get_distinct_identities`.)
- [x] Given a first boot after upgrade with no key file present, When the backend starts, Then exactly one identity change occurs and the documented migration step tells operators to re-issue tickets/entitlements referencing the old node id. (Migration Plan + `specs/endpoint-runtime.md` § "Node Identity Persistence".)
- [x] Given the Docker deployment with the persistent volume at `/data/iroh`, When the container is recreated, Then the node id is unchanged as long as the volume survives. (Holds by construction — the key file lives in the volume; live gate is booting the stack per Story 65's deployment guide.)
- [x] Given the new test files, When CI runs, Then spec-links, `clippy -D warnings` and `cargo fmt` checks all pass. (350 passed, 7 skipped; clippy/fmt clean.)
