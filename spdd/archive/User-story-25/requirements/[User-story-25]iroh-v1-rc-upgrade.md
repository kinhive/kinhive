# User Story 25: Upgrade Iroh to v1.0.0-rc.0

## Status

- State: Done
- Readiness: Implemented — upgrade complete, all tests pass
- Priority: High (unlocks Story 24 building blocks, security fixes, performance improvements)
- Depends on: None
- Blocks: Story 24 (active peer disconnection — uses `WeakConnectionHandle`)

## Story

As a backend maintainer, I want to upgrade from Iroh 0.98.x to v1.0.0-rc.0 (and related crates), so that we stay current with upstream, gain access to new connection lifecycle APIs, and avoid accumulating migration debt.

## Current Versions → Target Versions

| Crate         | Current | Target     | Breaking? |
| ------------- | ------- | ---------- | --------- |
| `iroh`        | 0.98.2  | 1.0.0-rc.0 | Yes       |
| `iroh-docs`   | 0.98.0  | 0.99.0     | Yes       |
| `iroh-blobs`  | 0.100.0 | 0.101.0    | Yes       |
| `iroh-gossip` | 0.98.0  | 0.99.0     | Yes       |

## Breaking Changes

### High Impact (requires code changes)

1. **`ConnectionInfo` → `Connection`**
   - `EndpointHooks::after_handshake` signature changes from `&ConnectionInfo` to `&Connection`
   - Affects: `src/auth.rs` — our whitelist enforcement hook
   - `Connection` exposes `alpn()`, `remote_id()`, `weak_handle()` directly

2. **iroh-gossip + iroh-docs updated internal deps**
   - Types from `iroh` core (like `EndpointId`, `SecretKey`) must be from compatible versions
   - Unified version resolution via Cargo should handle this

### Medium Impact (minor adjustments)

3. **`Source` enum made private / variants trimmed**
   - Check if any code references `Source` variants directly

4. **More `#[non_exhaustive]` enums**
   - Add wildcard arms to any match statements on iroh enums

5. **Path observation API redesigned**
   - If we observe connection paths/status anywhere, API may differ

### Low Impact (unlikely to affect us)

6. `Incoming::local_ip` → `Incoming::local_addr`
7. Portmapper metrics removed from public API
8. Custom transports feature gating
9. Relay auth token support (new feature, non-breaking)

## Affected Files

| File                                | APIs Used                                                                                                    |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `src/auth.rs`                       | `EndpointHooks`, `ConnectionInfo`→`Connection`, `AfterHandshakeOutcome`                                      |
| `src/lib.rs`                        | `Endpoint::builder(presets::N0)`, `Router`, ALPN constants, `FsStore`, `Docs::persistent`, `Gossip::builder` |
| `src/fs/watcher.rs`                 | `iroh_docs::{NamespaceId, AuthorId, api::DocsApi, api::Doc, store::Query}`                                   |
| `src/services/peer_service.rs`      | `iroh::EndpointId::from_str`, `iroh_docs::NamespaceId::from_str`                                             |
| `src/services/share_service.rs`     | `iroh_blobs::{api::Store, Hash}`, `iroh_docs::{api::DocsApi, api::Doc, store::Query}`                        |
| `src/protocol/entitlement_claim.rs` | `Connection`, ALPN handling                                                                                  |

## Implementation Plan

### Phase 1: Version bump and compile fixes

1. Update `Cargo.toml` dependency versions
2. Fix `auth.rs` — adapt `after_handshake` to new `WeakConnectionHandle` API
3. Fix any enum exhaustiveness errors (add `_ => ...` arms)
4. Fix any renamed/moved type imports
5. Verify `cargo check` passes

### Phase 2: Behavioral verification

1. Run full test suite (`cargo test`)
2. Verify iroh-docs database opens correctly (may need data dir reset)
3. Smoke test: start backend, create share, sync content
4. Verify `after_handshake` hook still correctly rejects unknown peers

### Phase 3: Cleanup

1. Remove any compatibility shims no longer needed
2. Update documentation referencing Iroh version
3. Note data directory migration requirement in README

## Acceptance Criteria

- [ ] All Iroh crates at target versions
- [ ] `cargo clippy -- -D warnings` passes
- [ ] `cargo test` passes (all existing tests green)
- [ ] Backend starts successfully and can create/join shares
- [ ] Auth hook rejects unauthorized peers at handshake
- [ ] No regression in sync flow (create share → issue ticket → join → content syncs)

## Risk Mitigation

- **Data migration**: Delete `.data/iroh` and let iroh recreate it on first run (no prod users).
- **API instability**: Pin to exact rc.0 version, not `^1.0.0-rc`
- **Rollback**: Git revert is straightforward if issues arise post-merge

## Scope Out

- Upgrading to future rc.1, rc.2 etc. (separate story per RC if needed)
- Implementing new features enabled by the upgrade (those go in Story 24 etc.)
- Performance benchmarking of new vs old version

## Archive

- archived: 2026-10-28
