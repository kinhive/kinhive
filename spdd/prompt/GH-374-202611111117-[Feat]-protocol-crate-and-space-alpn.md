# [Feat] Protocol crate and Space ALPN (rungs 1–3)

## Linked Work Items

- Story: #374
- Analysis: `spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md` (§ B.6 rungs 1–3; § Owner decisions)
- Predecessor: `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md` (R5, candidate D; this Canvas covers R5 Phase 2)
- Dependency: Story 70 (#185) — the three-peer test harness used by the rung 3 shadow-mode tests

Path convention: every `file:line` reference is on `origin/main` at `3440e71`, relative to
`packages/backend/src/` unless it starts with another top-level directory. Files under
`packages/protocol/` do not exist yet — they are created by rung 2.

## Requirements

1. Give a Space a typed identity (`SpaceId`) independent of `iroh_docs::NamespaceId`, without any wire change.
2. Make the app's `domain` module a leaf: no imports of `handlers`, `api_types` or `store`.
3. Extract a reusable workspace crate, `kinhive-protocol`, that a second consumer could link without the AGPL app, under `MIT OR Apache-2.0` and `publish = false`.
4. Keep the new crate visible to every gate the backend crate passes today: Docker build, CI change classifier, lefthook, SPDD commit-msg gate, CI workflows, spec-link audit.
5. Verify Space capabilities in the crate, with storage and mint policy supplied by the app through traits.
6. Serve a Space ALPN on `irpc 1.x` with FRAME-1, where no payload byte leaves before the capability decision and unauthenticated decode memory is bounded.
7. Move the blob gate behind the session capability, in shadow mode, and make it authoritative only after it agrees with the current gates.
8. Record the wire contract and the authorization rule as normative, test-bound text.

Out of scope (R5 Phases 3–5, own Canvas): rung 4 (manifest log and key service), rung 5 (reconsidering `reconciler` as a crate), rung 6 (licence and publication decision), the E2EE manifest for v2 Spaces, W1 writes, and the removal of `iroh-docs`/`iroh-gossip`. The two hand-rolled ALPNs `/kinhive/entitlement-claim/1` and `/kinhive/reshare-write/1` are not modified. The Story 98 catalog (#212) is a future Space ALPN request whose wire design waits for the skeleton built here.

## Entities

```mermaid
classDiagram
    class SpaceId {
        +NamespaceId inner
        +from(NamespaceId)
        +to_string()
        +from_str(s)
    }
    class Capability {
        +SpaceId space
        +CapabilityKind kind
        +verify(verifier)
    }
    class CapabilityVerifier {
        <<trait>>
        +verify(capability, peer)
    }
    class MintPolicy {
        <<trait>>
        +may_mint(space, peer, kind)
    }
    class SpaceRequest {
        <<enum, append-only>>
        Head
        Page
        Blob
    }
    class BoundedBytes {
        +const MAX usize
    }
    class BoundedVec {
        +const MAX usize
    }
    class CapabilityEnvelope {
        +dispatch(request)
    }
    class StrikeBudget {
        +u32 strikes
        +record_strike()
        +should_close()
    }
    class SpaceSession {
        +IrohProtocol handler
        +skip_bad_requests(true)
    }
    class BlobGate {
        +allow(capability, hash)
        +shadow_compare()
    }
    class Space {
        +SpaceId id
    }
    class Share
    Capability --> SpaceId
    SpaceRequest --> Capability : first field
    SpaceRequest --> BoundedBytes
    SpaceRequest --> BoundedVec
    CapabilityEnvelope --> CapabilityVerifier
    CapabilityVerifier --> MintPolicy
    SpaceSession --> CapabilityEnvelope
    SpaceSession --> StrikeBudget
    SpaceSession --> SpaceRequest
    BlobGate --> Capability
    Space --> SpaceId
    Share ..> Space : From
```

`Space` and `Share` stay in the app (`domain/space.rs`, `api_types.rs`); every other entity lives in `kinhive-protocol`. `SpaceId` is created in the app at rung 1 and moves into the crate at rung 2.

## Approach

- **Order.** Rung 1 is in-app refactoring with no new crate; rung 2 creates the crate and its plumbing in one commit; rung 3 adds the ALPN in shadow mode. A worker may stop at any rung boundary with a green tree.
- **Licence (owner decision Q1, final).** The crate is `MIT OR Apache-2.0` with `LICENSE-MIT` and `LICENSE-APACHE` in `packages/protocol/`, `publish = false`, version `0.0.0`. The app stays `AGPL-3.0-only` (`packages/backend/Cargo.toml:5`, `package.json:4`, `packages/web/package.json:4`); the root `LICENSE` governs the repo, the crate's own files govern the crate. Rationale: the crate is the unit meant for a second consumer, so permissive is its feature; the app is the owner's copyleft leverage. Permissive code links into an AGPL binary without friction, the reverse does not hold, and permissive-now can still be tightened later whereas AGPL-with-outside-contributions cannot be loosened without a rewrite or sign-off. `publish = false` keeps every safeguard of "extract internally, publish nothing": no crates.io release, no API stability promise.
- **Framing (Q2, final).** `irpc 1.x` inside `kinhive-protocol` only, with FRAME-1 from birth: `skip_bad_requests(true)` on every server of this ALPN, request enum append-only forever, capability in the first request of every stream, an app-level request size cap below `irpc::rpc::MAX_MESSAGE_SIZE` (16 MiB). Three hardening rules are part of the decision: bounded types on every outer request-enum field, a per-connection strike budget, and a single capability-envelope dispatcher. Reference: https://docs.rs/irpc/1.0.0/irpc/ and the analysis § A.2.1.
- **Spike gate.** A one-day throwaway spike (prototype 11 of R5 § 7.4) precedes rung 3. **Falsification trigger:** if any request type cannot carry the capability in its first message without contortions, or decode cost at the cap dominates capability-verification cost, or `irpc` 1.x semantics break within the protocol's first year, switch to hand-rolled postcard framing with a fixed capability header parsed first.
- **Wire freeze (Q3, final).** Iterate on `/kinhive/space/0`. Wire v1 freezes at the first release deployed beyond the owner's own hosts; at that point cut `/kinhive/space/1` with a clean 0-indexed request enum and `skip_bad_requests(true)` from its first release. Postcard discriminants are positional, so variants shipped on a frozen ALPN become permanent tombstones when retired. A wire commitment is distinct from a crate 1.0; the crate API stays unstable.
- **Name and placement (Q4, final).** `kinhive-protocol` at `packages/protocol`, alongside `packages/backend` and `packages/web`.
- **Existing ALPNs (Q5, final).** Left unchanged; `entitlement_claim` is deleted at R5 Phase 5 after mint-on-claim lands as a Space ALPN request, `reshare_write` at Phase 5 together with `ShareMode::Write`.
- **Catalog (Q6, final).** Story 98's per-peer catalog (#212) becomes a Space ALPN request; its wire design waits for task 6.
- **Dual `irpc`.** A direct `irpc = "1"` coexists with `irpc 0.17.0` pulled by `iroh-blobs 0.103.1`, `iroh-docs 0.101.0` and `iroh-gossip 0.101.0`. Accepted: no `irpc` type crosses between them; the cost is compile time and binary size.
- **Spec-link audit choice.** `scripts/check-spec-links.sh` is widened to scan `packages/protocol/tests` and `packages/protocol/src`, so protocol tests carry `/// Spec:` annotations like backend tests.
- **Wire spec location.** `packages/protocol/WIRE.md`, used consistently throughout.

## Structure

- Dependency direction: app (`kinhive-backend`) → `kinhive-protocol` → upstream (`irpc 1.x`, `iroh`, `postcard`, `serde`). Never the reverse.
- The crate never imports `axum`, `rusqlite` or the app's `domain`. Storage and policy enter through `CapabilityVerifier` and `MintPolicy` traits implemented in the app.
- The existing app module `packages/backend/src/protocol/` (`claim_locks.rs`, `entitlement_claim.rs`, `mod.rs`, `reshare_write.rs`) is the app's current ALPN surface and is unrelated to the new crate; it is not renamed or moved.
- Crate modules: `id` (`SpaceId` and the crate's own `CapabilityKind`), `capability` (`Capability`, `CapabilityVerifier`, `MintPolicy`), `bounded` (`BoundedBytes`, `BoundedVec`), `space` (`SpaceRequest`, `CapabilityEnvelope`, `StrikeBudget`, session constructor), `blob_gate`.
- The app mounts the session on its iroh router (`packages/backend/src/startup.rs:236-258`, the `IrohRouter::builder` chain that already accepts blobs, gossip, docs and the two hand-rolled ALPNs) and lists the ALPN in `IROH_ALPNS` and the `AuthHook` pre-filter (`packages/backend/src/auth.rs:42`, `:54`).

```mermaid
flowchart LR
    subgraph app [kinhive-backend AGPL-3.0-only]
        startup[startup router]
        authhook[auth AuthHook and IROH_ALPNS]
        impls[CapabilityVerifier and MintPolicy impls]
        oldalpn[protocol module entitlement-claim and reshare-write]
    end
    subgraph crate [kinhive-protocol MIT OR Apache-2.0 publish false]
        ids[id SpaceId]
        cap[capability]
        bounded[bounded types]
        space[space session and envelope]
        gate[blob_gate]
    end
    subgraph upstream [upstream]
        irpc1[irpc 1.x]
        iroh[iroh]
        blobs[iroh-blobs and iroh-docs with irpc 0.17]
    end
    startup --> space
    authhook --> space
    impls --> cap
    space --> cap
    space --> bounded
    gate --> cap
    cap --> ids
    space --> irpc1
    space --> iroh
    app --> blobs
```

No arrow leaves `kinhive-protocol` toward the app, and no arrow joins `irpc 1.x` to the `irpc 0.17` consumers.

## Operations

Tasks are grouped by rung. Each lists responsibility, files, signatures, logic and completion criterion.

### Gate

**Task 0 — Framing spike (throwaway, never committed).**

- Responsibility: validate the Q2 pick before rung 3.
- Files: a scratch crate outside the repository.
- Logic: serve one `server_streaming` head subscription and one `rpc` page fetch over `rpc::iroh_impl::IrohProtocol`; verify the capability before the first response byte; measure postcard request decode cost at the app-level size cap and compare with capability-verification cost.
- Completion: numbers recorded on issue #374. Gate: if the falsification trigger in § Approach fires, stop and replace task 6's framing with hand-rolled postcard and a fixed capability header parsed first; otherwise proceed.

### Rung 1 — in-app

**Task 1 — `SpaceId` newtype.**

- Responsibility: R1.
- Files: `packages/backend/src/domain/space.rs` (field at `:24`) plus the files carrying `NamespaceId` today: `services/share_service.rs`, `fs/watcher.rs`, `sync/progress.rs`, `services/peer_service.rs`, `services/reshare_service.rs`, `handlers/join_pipeline.rs`, `startup.rs`, `services/invite_service.rs`, `services/blob_reclaim.rs`, `handlers/tickets.rs`, `handlers/peer_api.rs`, `handlers/entitlements.rs` (50 occurrences across 13 files).
- Signatures: `pub struct SpaceId(iroh_docs::NamespaceId);` with `impl From<NamespaceId> for SpaceId`, `impl From<SpaceId> for NamespaceId`, `impl Display`, `impl FromStr` matching the string form handlers serialise today.
- Logic: change field and parameter types; convert at the `iroh-docs` boundary only. Same 32 bytes, no wire or API change.
- Completion: `cargo check --tests` clean; the backend test suite green; OpenAPI output byte-identical.

**Task 2 — Break the `domain` cycle.**

- Responsibility: R2.
- Files: `packages/backend/src/domain/space.rs:43-56` (remove `to_api_share`), `packages/backend/src/api_types.rs` (add `impl From<&Space> for Share`, including the `ShareCapability::{Write,Read}` mapping currently at `domain/space.rs:53-54`), `packages/backend/src/handlers/shares.rs:39` (`.map(Share::from)`), `packages/backend/src/domain/event_emitter.rs` moved under `packages/backend/src/store/` with its imports at `:5`, `:6`, `:129` and every `use` site updated.
- Completion: `grep -rE 'crate::(handlers|api_types|store)' packages/backend/src/domain/` returns nothing; `cargo check --tests` clean.

### Rung 2 — the crate

**Task 3 — Create `kinhive-protocol`.**

- Responsibility: R3.
- Files: `packages/protocol/Cargo.toml`, `packages/protocol/LICENSE-MIT`, `packages/protocol/LICENSE-APACHE`, `packages/protocol/src/lib.rs`, `packages/protocol/WIRE.md` (stub naming the ALPN and FRAME-1), root `Cargo.toml:1-4` (`members` gains `"packages/protocol"`), `packages/backend/Cargo.toml` (path dependency).
- Signatures: `[package] name = "kinhive-protocol"`, `version = "0.0.0"`, `license = "MIT OR Apache-2.0"`, `publish = false`.
- Logic: move `SpaceId` into `kinhive_protocol::id`; the app re-imports it. `CapabilityKind` stays where it is: it is a re-export of `iroh_docs::CapabilityKind` (`domain/space.rs:15`, `startup.rs:343`), and `iroh-docs` leaves the tree at R5 Phase 5. The crate defines its own `CapabilityKind` (`Read`/`Write`) with `From`/`Into` conversions at the app boundary, so the crate never depends on `iroh-docs` for a type that is scheduled for deletion.
- Completion: `cargo check --workspace --tests` clean; `cargo tree -p kinhive-protocol` shows no `axum`, `rusqlite` or `kinhive-backend`.

**Task 4 — Plumbing, same commit as task 3.**

- Responsibility: R4.
- Files and edits:
  - `packages/backend/Dockerfile:8-17` — the dependency-caching stage also copies `packages/protocol/Cargo.toml` and writes a dummy `packages/protocol/src/lib.rs`.
  - `scripts/ci-changed-scopes.sh:38-43` — `touches_backend()` adds `packages/protocol/*`. `touches_generated()` (`:53-60`) already matches `*/Cargo.toml`; no change there.
  - `scripts/tests/ci-changed-scopes.test.sh` (cases at `:35,40,47,79-81`) — add a `packages/protocol/src/lib.rs` case asserting `backend=true`, next to the `packages/backend/src/lib.rs` one.
  - `lefthook.yml:32` and `:39` — globs cover `packages/protocol/**/*.rs`; `:44` and `:47` switch to `cargo fmt --all` and `cargo clippy --workspace --tests -- -D warnings`.
  - `scripts/hooks/commitmsg-spdd-instruction-gate.sh:38` — pattern adds `packages/protocol/src/` and `packages/protocol/tests/`; `:115` adds `'packages/protocol/src/'` to the behaviour-change diff.
  - `.github/workflows/compile-check.yml:91`, `.github/workflows/ci.yml:80,330,332,344,520` — `--workspace` instead of `--manifest-path packages/backend/Cargo.toml`. Workflow edits ship in their own PR if the pushing identity lacks workflow permission.
  - `scripts/check-spec-links.sh:27-28` — add `PROTOCOL_TESTS="packages/protocol/tests"` and include `packages/protocol/src` in the scan.
- No change needed: `scripts/hooks/advisory-spdd-lint.sh` has no source-path globs; a `packages/protocol/` path containing `sync|auth|entitlement|cedar|ticket|permission` fires its advisory as designed. `scripts/check-spec-paths.sh:101` already accepts `packages/*`.
- Completion: Docker image builds; the classifier test passes with the new case; a probe commit staging `packages/protocol/src/` without `Story:` is rejected by the commit-msg gate.

### Rung 3 — Space ALPN in shadow mode

**Task 5 — Capability type and verifier.**

- Responsibility: R5.
- Files: `packages/protocol/src/capability.rs`, app impls in `packages/backend/src/services/`.
- Signatures: `pub struct Capability { space: SpaceId, kind: CapabilityKind, /* proof fields, bounded */ }`; `pub trait CapabilityVerifier { fn verify(&self, cap: &Capability, peer: &iroh::PublicKey) -> Result<Verified, CapabilityError>; }`; `pub trait MintPolicy { fn may_mint(&self, space: &SpaceId, peer: &iroh::PublicKey, kind: CapabilityKind) -> bool; }`.
- Logic: pure verification in the crate; lookups through the traits.
- Completion: unit tests for accept, wrong space, wrong peer, insufficient kind.

**Task 6 — Space ALPN session.**

- Responsibility: R6.
- Files: `packages/protocol/src/bounded.rs`, `packages/protocol/src/space.rs`, `packages/backend/src/startup.rs` (router mount in the `IrohRouter::builder` chain at `:236-258`), `packages/backend/src/auth.rs:42,54`.
- Signatures: `pub const SPACE_ALPN: &[u8] = b"/kinhive/space/0";` `pub struct BoundedBytes<const MAX: usize>(Vec<u8>);` and `BoundedVec<T, const MAX: usize>` with `Deserialize` impls that reject a length prefix above `MAX` before allocating; `#[rpc_requests(message = …)] pub enum SpaceRequest { … }` whose every variant takes the capability first and only bounded or fixed-size fields; `pub struct CapabilityEnvelope<V: CapabilityVerifier>`; `pub struct StrikeBudget`.
- Logic:
  1. Every server is built with `skip_bad_requests(true)`; the enum is append-only.
  2. `BoundedBytes`/`BoundedVec` cap unauthenticated decode memory in the deserializer; the app-level request cap sits below 16 MiB.
  3. One `CapabilityEnvelope` extracts and verifies the capability before dispatching any `rpc` or `server_streaming` body; handlers receive only verified requests.
  4. `StrikeBudget` bounds per-connection stream concurrency and counts undecodable frames and rejected capabilities; above the limit the connection is closed.
  5. Application error codes start at 16.
  6. Mounted behind a configuration flag; verifier runs in shadow mode (decision logged, current gates authoritative). `SPACE_ALPN` added to `IROH_ALPNS` and the `AuthHook` managed list.
- Completion: tests prove a `server_streaming` head subscription sends nothing before the capability decision; an oversize length prefix is rejected without large allocation; N bad frames close the connection; an unverified request reaches no handler.

```mermaid
sequenceDiagram
    participant C as Client host-a
    participant R as iroh router host-b
    participant S as SpaceSession
    participant E as CapabilityEnvelope
    participant V as CapabilityVerifier
    participant H as Head handler
    C->>R: open stream on space 0 ALPN
    R->>S: accept via IrohProtocol
    C->>S: SubscribeHead with capability first
    S->>S: bounded postcard decode
    alt decode fails or oversize
        S->>S: record strike
        S-->>C: reset stream
    else decoded
        S->>E: dispatch request
        E->>V: verify capability and peer
        alt rejected
            V-->>E: error
            E->>S: record strike
            E-->>C: error code 16 or above
        else verified
            V-->>E: ok
            E->>H: server_streaming body
            loop each new head
                H-->>C: head update
            end
        end
    end
```

**Task 7 — Blob gate moved in.**

- Responsibility: R7.
- Files: `packages/protocol/src/blob_gate.rs`, app wiring alongside the current blob gates.
- Logic: the gate decides by session capability instead of ticket-store lookup; runs in shadow mode next to the current gates and logs disagreements; becomes authoritative only after a three-peer run (Story 70, #185) shows full agreement.
- Completion: shadow-agreement test on the three-peer harness passes with zero disagreements.

### Docs and specs

**Task 8 — Wire spec and normative statements.**

- Responsibility: R8.
- Files: `packages/protocol/WIRE.md`, `specs/authorization.md`, `specs/space-identity.md`.
- Logic: `WIRE.md` gets framing (length-prefixed postcard, one QUIC stream pair per request), ALPN `/kinhive/space/0`, FRAME-1 as a normative rule, the capability-in-first-request rule, the error-code range 16+. `specs/authorization.md` gains, under `§ Defence-in-Depth Layers` or `§ Blob-Level Authorization`, a statement with a stable ID: the Space ALPN decides before it sends any payload — no head, no manifest page and no blob byte goes out before the capability decision (recorded as P-CAP-09 in the R5 analysis, not in any spec today), bound to task 6's test. `specs/space-identity.md` § Space Is the Core Domain Unit uses `SpaceId` where it says `NamespaceId`.
- Completion: `pnpm check:spec-links` passes with the new bound test.

## Norms

- Rust: `cargo fmt`, `cargo clippy --tests -- -D warnings` on the whole workspace; errors via typed error enums in the crate, no panics on peer input.
- Tests: `cargo nextest` with `--test-threads 2` locally; every test that proves a spec statement carries `/// Spec: specs/<file>.md § "<heading>"`.
- Comments describe current behaviour; no history narration.
- Generated OpenAPI artifacts are regenerated if any endpoint type changes (rung 1 must not change them).
- Commits: implementation commits carry `SPDD: full`, `Story: #374`, `Instructions-Read:`; never `--no-verify`.

## Safeguards

- `kinhive-protocol` never imports `axum`, `rusqlite` or the app's `domain`; arrows point app → protocol → upstream only.
- No `irpc` type crosses into `iroh-blobs` or `iroh-docs`.
- The request enum is append-only; a retired variant stays as a reserved tag forever.
- No payload byte leaves the Space ALPN before the capability decision.
- Every field of the outer request enum is bounded at the type level; `MAX_MESSAGE_SIZE` is not the authorization boundary.
- `skip_bad_requests(true)` never ships without the strike counter.
- One capability-envelope dispatcher; no handler is reachable around it.
- `publish = false` stays until a second real consumer exists and the owner decides publication.
- `/kinhive/space/0` is pre-release; `/kinhive/space/1` is cut only at the freeze point, with a clean 0-indexed enum.
- `/kinhive/entitlement-claim/1` and `/kinhive/reshare-write/1` are not touched before their fold.
- The spike gate's falsification trigger is honoured before task 6 starts.
- The shadow verifier and blob gate are not authoritative before shadow agreement is proven.
- No infrastructure identifiers in any artifact; use `host-a`/`host-b`.
- The implementation commits carry `Story: #374`; this Canvas lands as a docs-only commit.

## Cross-section consistency check

| Entity             | Structure                   | Operations | Requirement |
| ------------------ | --------------------------- | ---------- | ----------- |
| SpaceId            | id module                   | 1, 3       | R1, R3      |
| Space / Share      | app, `From` conversion      | 2          | R2          |
| Capability         | capability module           | 5          | R5          |
| CapabilityVerifier | capability module, app impl | 5, 6       | R5, R6      |
| MintPolicy         | capability module, app impl | 5          | R5          |
| SpaceRequest       | space module                | 6          | R6          |
| BoundedBytes / Vec | bounded module              | 6          | R6          |
| CapabilityEnvelope | space module                | 6          | R6          |
| StrikeBudget       | space module                | 6          | R6          |
| SpaceSession       | space module, router mount  | 6          | R6          |
| BlobGate           | blob_gate module            | 7          | R7          |

| Task | Requirement |
| ---- | ----------- |
| 0    | R6 (gate)   |
| 1    | R1          |
| 2    | R2          |
| 3    | R3          |
| 4    | R4          |
| 5    | R5          |
| 6    | R6          |
| 7    | R7          |
| 8    | R8          |
