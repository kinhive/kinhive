# REASONS Canvas: Upgrade the Iroh Crate Family to 1.4.x

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder.
- Story 67 — `requirements/[User-story-67]upgrade-iroh-family-to-1-4-x.md` (primary).
- Analysis: `spdd/analysis/GGQPA-XXX-202610232337-[Analysis]-upgrade-iroh-family-to-1-4-x.md`.

## R — Requirements

### Goal

Move the backend from `iroh = "=1.0.0-rc.0"` (+ stale satellites) to the stable `iroh 1.4.1` family, keeping behavior and the HTTP contract, while retiring canary-relay dependence and the RUSTSEC-affected rustls versions.

### In Scope

- Bump `iroh`, `iroh-blobs`, `iroh-docs`, `iroh-gossip` in `packages/backend/Cargo.toml`; regenerate `Cargo.lock`.
- Compile-driven migration of endpoint construction, ticket handling, remote-info inference, blob/gossip plumbing, and test helpers.
- Re-measure (and if needed correct) `connectionPath` inference in `handlers/peer_api.rs` against the new `RemoteInfo` API.
- Full local gate + two-host live e2e (Story 66 environment); spec touch-up in `specs/endpoint-runtime.md` if semantics changed.

### Out of Scope

- Self-hosted relays; UI changes beyond truthful `connectionPath`; unrelated dependency bumps; non-unix support.

### Acceptance Criteria

- [ ] Given `Cargo.toml`, When inspected, Then the iroh family resolves to `iroh 1.4.1`, `iroh-blobs 0.103.1`, `iroh-docs 0.101.0`, `iroh-gossip 0.101.0`.
- [ ] Given the workspace, When fmt/clippy/nextest run, Then all green (350+ tests) and `check:openapi:generated` passes.
- [ ] Given the dependency tree, When checked, Then no rustls affected by RUSTSEC-2026-0346..0349 remains.
- [ ] Given both hosts after deploy, When logs are read, Then no `iroh-canary` string appears (production relay set).
- [ ] Given a live transfer, When `GET /api/peers` is polled mid-transfer, Then `connectionPath` reports `Direct` or `Relay`, never stuck at `unknown`.
- [ ] Given the share→invite→redeem e2e post-upgrade, When run, Then files sync and byte counters show predominantly direct traffic.
- [ ] Given `specs/endpoint-runtime.md`, When reviewed, Then changed semantics are recorded (or an explicit "unchanged" note).

### Non-functional Requirements

- Performance: no throughput regression vs the rc.0 baseline (byte-counter e2e is the yardstick).
- Security: TLS stack free of the cited RUSTSEC advisories; no new trust surface (`secret.key` semantics unchanged).
- Observability: startup logs keep node id + bind lines; relay URLs visible in logs for verification.

## E — Entities

```mermaid
classDiagram
    class IrohFamily {
      +String iroh "1.4.1"
      +String iroh_blobs "0.103.1"
      +String iroh_docs "0.101.0"
      +String iroh_gossip "0.101.0"
    }
    class BuildEndpoint {
      +secret_key SecretKey
      +bind_port Option~u16~
      +presets N0
    }
    class ConnectionPathInference {
      +infer(RemoteInfo) ConnectionPath
    }
    IrohFamily --> BuildEndpoint : compiles against
    BuildEndpoint --> ConnectionPathInference : supplies RemoteInfo
```

- **IrohFamily** — the dependency set in `packages/backend/Cargo.toml` (read-only reference for behavior; the entity being changed).
- **BuildEndpoint** — `build_endpoint` in `packages/backend/src/lib.rs`; invariants: persisted `secret.key` (Story 64), `IROH_BIND_PORT` dual-stack pinning (Story 63), N0 preset with production relays after the bump.
- **ConnectionPathInference** — `infer_connection_path_from_remote_info` in `handlers/peer_api.rs`; invariant: returns `Direct`/`Relay`/`Unknown` without leaking raw addresses.

## A — Approach

### Chosen Strategy

One PR, family bumped together, compile-driven migration module by module, full static gates, then the Story 66 two-host live e2e (including the iptables byte-counter method) as the behavioral gate; `connectionPath` measured before/after and fixed in-place if still wrong.

### Rejected Alternatives

- Two-step core-then-satellites bump — the crates release as a compatible set (`iroh-docs 0.101` pulls `iroh-blobs ^0.103`); the intermediate is untestable.
- Staying on rc.0 with patched deps — canary relay set and transport fixes are upstream-only; forking iroh is out of proportion.

### Migration / Rollout

No feature flags. Rollout = merge (CI builds + publishes images via the existing `ci.yml` Docker Image Publish job) → `ansible-playbook` on both hosts → live e2e. Both hosts upgrade together; identity (`secret.key`) and share data are untouched by the bump.

## S — Structure

### Module / Package Layout

- `packages/backend/` — the whole Rust workspace (migration surface).
- `packages/backend/tests/` — integration tests + `common/` harness.

### New Files

- None.

### Modified Files

- `packages/backend/Cargo.toml`, `Cargo.lock` — version requirements + resolved tree.
- `packages/backend/src/lib.rs` — endpoint builder API adaptations (presets/hooks/secret_key/bind).
- `packages/backend/src/handlers/peer_api.rs` — `RemoteInfo` inference re-checked/corrected.
- `packages/backend/src/services/invite_service.rs`, `handlers/join_pipeline.rs`, `services/share_service.rs` — `DocTicket`/capability API drift.
- `packages/backend/src/sync/*`, `store/*`, `protocol/*` — compile fixes as revealed.
- `packages/backend/tests/common/*` + affected test files — preset/relay-mode builder drift.
- `specs/endpoint-runtime.md` — semantics note if anything changed (else explicit "unchanged").

### External Contracts

- None changed: HTTP API and ticket wire formats stay as-is (`check:openapi:generated` gate); the DocTicket string format may change with upstream serialization — covered by the claim lookup fix on `fix/entitlement-claim-lookup` (entitlement-based resolution is serialization-agnostic).

## O — Operations

This is a dependency migration; operations are the compile/test/deploy steps rather than new methods. For each touched function the contract is "same signature or adapted, same behavior":

- **`build_endpoint(data_dir: &Path, auth_hook: AuthHook) -> anyhow::Result<Endpoint>`** (`lib.rs`) — Preconditions: data dir writable. Postconditions: endpoint with persisted `secret.key`, pinned `IROH_BIND_PORT` binds, N0 preset. Side effects: creates/loads `secret.key`, logs node id + bind. Error modes: unchanged (fail-fast on bind conflict, corrupt key).
- **`infer_connection_path_from_remote_info(Option<RemoteInfo>) -> ConnectionPath`** (`peer_api.rs`) — Postconditions: `Direct` iff an active IP path is used, `Relay` iff only relay, else `Unknown`; recomputed against the new `RemoteInfo` semantics and re-verified live.
- **`create_invite` / `redeem_invite` / `validate_local_ticket`** — unchanged behavior; only the iroh ticket type's construction/serialization calls adapt.

Sequence for the live gate (reuse of Story 66's flow): create share → invite (`expires_after` constraint once `fix/entitlement-claim-lookup` merges) → redeem on host B → transfer → poll `sharePeers` + read iptables INPUT counters per peer address.

## N — Norms

- SPDD full flow for this story; commit trailers `SPDD: full` + `Instructions-Read` (+ `SPDD-Prompt`), reconciliation commit after the live gate (repo convention from Stories 63–66).
- Lint/format/tests enforced by lefthook (never `--no-verify`); `cargo fmt`, `clippy -D warnings`, nextest.
- Version-bump policy: pre-release advancement is a tier-3 change (explicit `Cargo.toml` edit) per `spdd-workflow`; pinning style (`=1.4.1` vs `1.4.1`) follows the repo's existing exact-pin convention unless decided otherwise in the PR.
- Testing conventions: unit tests in-source, integration in `packages/backend/tests/` with `/// Spec:` links (gate `check:spec-links`).

## S — Safeguards

### Unit Tests

- Existing 350+ suite must stay green; adjust only where API drift forces it (never weaken assertions).

### Integration / Contract Tests

- `packages/backend/tests/` — endpoint construction, identity persistence, claim/join pipeline, multi-source download; all re-run against the new family.
- `pnpm check:openapi:generated` + `pnpm check:spec-links` — contract and spec-link gates.

### Static / Lint Rules

- `cargo clippy --tests -- -D warnings`, `cargo fmt --check`, CI suite unchanged.

### Observability

- Startup logs (node id, bind) preserved; live verification greps logs for `iroh-canary` (must be absent) and reads `sharePeers.connectionPath` during transfers.

### Rollback Plan

- Revert the PR (restore `Cargo.toml` pins + lockfile) and re-run the Ansible playbook; data (`secret.key`, SQLite, blobs) is version-agnostic and survives. Images are tagged `sha-<short>` in GHCR for pinning a known-good build.

## Consistency Findings

- Every entity in **E** maps to **O** (`BuildEndpoint` → `build_endpoint`, `ConnectionPathInference` → `infer_connection_path_from_remote_info`) or is a read-only reference (IrohFamily).
- Every acceptance criterion maps to a Safeguards check or the documented live gate; the `connectionPath` criterion has both a live probe and the inference unit behind it.
- The `fix/entitlement-claim-lookup` branch (PR #22) removes the byte-exact ticket-string dependency; this migration may change `DocTicket` serialization, which that fix already tolerates — sequencing note: merge #22 before or with this story to keep constrained invites working.
