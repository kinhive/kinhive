# Backend Crate Splitting Analysis

## Current State

- Single crate: `backend-rs` (~7,500 lines across 30+ source files)
- All modules share one `Cargo.toml` with 24 runtime dependencies
- Compile time is dominated by `cedar-policy`, `iroh-*`, and `rusqlite` (bundled SQLite)
- Root `Cargo.toml` workspace has a single member: `packages/backend`

## Module Dependency Graph

```mermaid
graph TD
    LIB[lib.rs<br/>AppState + routing + factory]
    HANDLERS[handlers/*<br/>HTTP API layer]
    PEER_API[peer_api.rs<br/>Peer HTTP handlers]
    API_TYPES[api_types.rs<br/>Request/response types]

    TICKET_STORE[ticket_store.rs<br/>SQLite ticket persistence]
    ENT_STORE[entitlement_store.rs<br/>SQLite entitlement ops]
    GRANT_STORE[peer_grant_store.rs<br/>SQLite peer grants]
    MIRROR[mirror_state.rs<br/>SQLite mirror tracking]

    POLICY[ticket_policy.rs<br/>Cedar engine + constraints]
    AUTH[auth.rs<br/>Iroh AuthHook]
    TRUSTED[trusted_peers.rs<br/>JSON whitelist]
    CLAIM[entitlement_claim.rs<br/>Custom ALPN protocol]

    RECONCILER[reconciler.rs<br/>Sort-merge diffing]
    SYNC[sync/*<br/>Mirror lifecycle]
    FS[fs/*<br/>Filesystem watching]
    ACTIVITY[activity.rs<br/>Event logging]

    LIB --> HANDLERS
    LIB --> PEER_API
    LIB --> AUTH
    LIB --> CLAIM
    LIB --> SYNC
    LIB --> FS

    HANDLERS --> API_TYPES
    HANDLERS --> TICKET_STORE
    HANDLERS --> POLICY
    HANDLERS --> MIRROR
    HANDLERS --> SYNC
    HANDLERS --> FS
    HANDLERS --> RECONCILER
    HANDLERS --> ACTIVITY

    PEER_API --> GRANT_STORE
    PEER_API --> AUTH
    PEER_API --> ACTIVITY

    TICKET_STORE --> POLICY
    ENT_STORE --> POLICY
    SYNC --> RECONCILER
    AUTH --> GRANT_STORE
```

## Recommendation: Don't Split Yet

### Why not now

1. **Single deployment target** — the backend is one binary, not a library consumed by other crates
2. **No parallel compilation benefit** — with one consumer, workspace crates compile sequentially anyway
3. **Incremental builds already fast** — after initial compile, changes recompile only affected modules
4. **Premature abstraction risk** — crate boundaries force public API stability; the code is still evolving rapidly
5. **Overhead** — each crate needs its own `Cargo.toml`, feature flags, version management, and CI config

### When it WOULD make sense

- **Multiple binaries** sharing core logic (e.g., CLI tool + server + mobile FFI)
- **Library consumers** — if `reconciler` or `ticket_policy` need to be used in a separate project
- **Compile time exceeding 2+ minutes** for incremental builds
- **Team scaling** — separate crate ownership when multiple developers own different subsystems

## If You Do Split Later: Recommended Boundaries

### Tier 1: Low-risk, high-value extractions

| Crate                   | Modules            | Lines | Why                                                                   |
| ----------------------- | ------------------ | ----- | --------------------------------------------------------------------- |
| `kinhive-reconciler` | `reconciler.rs`    | ~700  | Pure algorithm, zero IO deps, reusable in CLI tools                   |
| `kinhive-policy`     | `ticket_policy.rs` | ~530  | Self-contained Cedar engine, only depends on `cedar-policy` + `serde` |

### Tier 2: Moderate refactoring required

| Crate                    | Modules                                                                 | Lines  | Why                                                             |
| ------------------------ | ----------------------------------------------------------------------- | ------ | --------------------------------------------------------------- |
| `kinhive-persistence` | `ticket_store`, `entitlement_store`, `peer_grant_store`, `mirror_state` | ~1,800 | All SQLite ops; would need shared migration loader              |
| `kinhive-fs`          | `fs/*`                                                                  | ~730   | Generic filesystem watching; only depends on `notify` + `tokio` |

### Tier 3: Keep internal

| Module                                                | Why keep                                                  |
| ----------------------------------------------------- | --------------------------------------------------------- |
| `auth.rs`, `trusted_peers.rs`, `entitlement_claim.rs` | Tightly coupled to iroh's ALPN/endpoint architecture      |
| `handlers/*`, `peer_api.rs`, `api_types.rs`           | HTTP-specific, changes with every API evolution           |
| `sync/*`                                              | Orchestration layer binding reconciler + fs + persistence |

## Workspace Layout (If Split)

```
Cargo.toml                          # workspace root
├── crates/
│   ├── reconciler/
│   │   ├── Cargo.toml              # serde only
│   │   └── src/lib.rs              # reconciler.rs content
│   └── policy/
│       ├── Cargo.toml              # cedar-policy, serde, chrono
│       └── src/lib.rs              # ticket_policy.rs content
└── packages/
    └── backend/
        ├── Cargo.toml              # depends on kinhive-reconciler, kinhive-policy
        └── src/...
```

## Action

- [ ] Revisit when adding a second binary target (CLI tool, health dashboard) or when incremental compile exceeds 2 minutes
