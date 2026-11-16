# [Feat] Protocol crate and Space ALPN (rungs 1–3)

## Linked Work Items

- Story: #374
- Analysis: `spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md` (§ B.6 rungs 1–3; § Owner decisions)
- Predecessor: `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md` (R5, candidate D; this Canvas covers R5 Phase 2)
- Dependency: Story 70 (#185) — the three-peer test harness used by the rung 3 shadow-mode tests
- Precondition: **R5 Phase 0 is done** before any rung here lands (the analysis Readiness line). Rung 3 additionally waits on the widened spike in Task 0.

Path convention: every `file:line` reference is on `origin/main` at `3440e71`, relative to `packages/backend/src/` unless it starts with another top-level directory; test files are relative to `packages/backend/tests/`. Files under `packages/protocol/` do not exist yet — they are created by rung 2. `.github/workflows/ci.yml` has grown 8 lines since that snapshot (the same commands sit at `:80,338,340,352,528` on `4d7e533`), which matters for Task 4a: it is the one edit a human may apply by hand.

## Requirements

1. Give a Space a typed identity (`SpaceId`) that is independent of `iroh_docs::NamespaceId`, without any wire change, and that leaves `domain/` free of `iroh_docs`.
2. Make the app's `domain` module a leaf: no imports of `handlers`, `api_types` or `store`.
3. Extract a reusable workspace crate, `kinhive-protocol`, that a second consumer could link without the AGPL app, under `MIT OR Apache-2.0` and `publish = false`, and without inheriting `iroh-docs`, `iroh-blobs` or `irpc 0.17`.
4. Keep the new crate visible to every gate the backend crate passes today: Docker build, CI change classifier, lefthook, SPDD commit-msg gate, CI workflows, spec-link audit, `package.json` test scripts.
5. Verify Space capabilities in the crate, with storage and mint policy supplied by the app through async traits.
6. Serve a Space ALPN on `irpc 1.x` with FRAME-1, fail-closed from the first release, where no payload byte leaves before the capability decision and the unauthenticated frame exposure is bounded by concurrency rather than assumed away.
7. Move the blob gate behind the session capability, in shadow mode against the current gates, and make it authoritative only after it agrees with them.
8. Record the wire contract and the authorization rule as normative, test-bound text.

Out of scope, named so it does not fall out silently:

- **Rung 4** (manifest log and key service) and with it the `Head`/`Page` requests: they need a manifest log that does not exist yet.
- **Rung 5** (`reconciler` as a crate), **rung 6** (publication decision).
- **The Cedar reduction** — the other half of R5 Phase 2. Mint-on-claim lands here; collapsing the dual Cedar/typed-constraint representation does not, and needs its own Canvas.
- **Blob transfer on the Space ALPN.** § A.2.5 keeps the per-(collection, hash) gate as an `iroh-blobs` interception; a `Blob` request variant would contradict that and, on an append-only enum, become a permanent tag.
- The E2EE manifest for v2 Spaces, W1 writes, and the removal of `iroh-docs`/`iroh-gossip`.
- The two hand-rolled ALPNs `/kinhive/entitlement-claim/1` and `/kinhive/reshare-write/1` are not modified. `entitlement_claim` is deleted at R5 Phase 5, when mint-on-claim has replaced it.
- The Story 98 catalog (#212): a future Space ALPN request whose wire design waits for this skeleton.

## Entities

```mermaid
classDiagram
    class SpaceId {
        +[u8; 32] inner
        +to_bytes()
        +from_bytes()
        +to_string()
        +from_str(s)
    }
    class SpaceCapability {
        <<enum>>
        Read
        Write
    }
    class Capability {
        +SpaceId space
        +SpaceCapability kind
    }
    class CapabilityVerifier {
        <<trait, async>>
        +verify(capability, peer)
    }
    class MintPolicy {
        <<trait, async>>
        +may_mint(space, peer, kind)
    }
    class SpaceRequest {
        <<enum, append-only>>
        Mint
    }
    class MintRequest {
        +BoundedBytes ticket
        +SpaceCapability requested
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
        +u32 decode_failures
        +record_strike()
        +should_close()
    }
    class SpaceProtocol {
        +ProtocolHandler accept()
        +Semaphore concurrency
    }
    class SessionCapabilityCache {
        +insert(peer, capability, ttl)
        +get(peer)
        +evict(peer)
    }
    class BlobGate {
        +allow(peer, hash_bytes)
        +shadow_compare()
    }
    class Space {
        +SpaceId id
        +SpaceCapability capability
    }
    class Share
    Capability --> SpaceId
    Capability --> SpaceCapability
    SpaceRequest --> MintRequest
    MintRequest --> BoundedBytes
    CapabilityEnvelope --> CapabilityVerifier
    CapabilityEnvelope --> MintPolicy
    SpaceProtocol --> CapabilityEnvelope
    SpaceProtocol --> StrikeBudget
    SpaceProtocol --> SpaceRequest
    SessionCapabilityCache --> Capability
    BlobGate --> SessionCapabilityCache
    Space --> SpaceId
    Space --> SpaceCapability
    Share ..> Space : From
```

`Space` and `Share` stay in the app (`domain/space.rs`, `api_types.rs`); every other entity lives in `kinhive-protocol`. `SpaceId` and `SpaceCapability` are created in the app at rung 1 and move into the crate at rung 2.

## Approach

- **Order.** Rung 1 is in-app refactoring with no new crate; rung 2 creates the crate and its plumbing; rung 3 adds the ALPN. A worker may stop at any rung boundary with a green tree. Per #374 Open Question 1 (2026-11-15), rung 3 splits into **rung 3a** (model-independent primitives: `Capability`, `CapabilityVerifier`, `StoreCapabilityVerifier`, `BoundedBytes`/`BoundedVec`, `SPACE_ALPN`, `StrikeBudget`, generic `SpaceProtocol<R, D>` + `SpaceRequestDispatcher<R>`, `AuthHook` managed-ALPN registration, `WIRE.md`, `AUTH-044`, and `specs/space-identity.md` `SpaceId` update) and **rung 3b** (concrete `SpaceRequest` enum variants, `MintPolicy` if kept, router mount, and `blob_gate` shadow wiring once the delegation fork is answered, keeping positional discriminant `0` on `/kinhive/space/0` clean).
- **Workflow changes land first.** `--workspace` is a no-op while the workspace has one member, so the CI workflow edit is a pure widening that can land before the crate exists. It must: otherwise the crate's commit sits in a window where CI on `main` skips protocol clippy and tests — the "invisible to every gate" state this Canvas exists to prevent. The pushing identity carries `workflows: write` — `0a71e12` touched `ci.yml` as `baterja-tsuchi[bot]` — so a worker pushes that diff (Task 4a) before rung 2 is pushed; only a `refusing to allow a GitHub App to create or update workflow` refusal hands it to the owner.
- **Licence (owner decision Q1, final).** The crate is `MIT OR Apache-2.0` with `LICENSE-MIT` and `LICENSE-APACHE` in `packages/protocol/`, `publish = false`, version `0.0.0`. The app stays `AGPL-3.0-only` (`packages/backend/Cargo.toml:5`, `package.json:4`, `packages/web/package.json:4`); the root `LICENSE` governs the repo, the crate's own files govern the crate. Rationale: the crate is the unit meant for a second consumer, so permissive is its feature; the app is the owner's copyleft leverage. Permissive code links into an AGPL binary without friction, the reverse does not hold, and permissive-now can still be tightened later whereas AGPL-with-outside-contributions cannot be loosened without a rewrite or sign-off. `publish = false` keeps every safeguard of "extract internally, publish nothing": no crates.io release, no API stability promise.
- **Framing (Q2, final).** `irpc 1.x` inside `kinhive-protocol` only, with FRAME-1 from birth: request enum append-only forever, the first request of every stream carries its proof (a capability, or a ticket on the one mint variant), and the envelope verifies it before any handler body runs or any response byte leaves.

  The hardening is written against what `irpc 1.0` actually offers, not against what would be convenient:

  1. **The frame buffer is allocated before decode and is not cappable through the API.** `read_request_frame` (`rpc.rs:1891-1928`) reads the varint length, rejects it above `pub const MAX_MESSAGE_SIZE` (16 MiB, `rpc.rs:149`), then runs `vec![0; size as usize]` (`:1911`) and only then `postcard::from_bytes`. `Handler` exposes no size setter — only `skip_bad_requests`. So the unauthenticated allocation floor is 16 MiB per in-flight request, and the only lever is **concurrency**: a permit taken before `read_request_raw` and shared across connections bounds the exposure at `permits × 16 MiB`. Bounded wrapper types do not bound that allocation; they bound amplification _inside_ a frame (a `Vec<Vec<u8>>` with many small entries), and postcard already refuses a length longer than the remaining input. The Canvas states the first and keeps the second as a cheap, honest defence.
  2. **The strike counter needs a hand-written accept loop.** `skip_bad_requests` is a method on `Handler`, and in skip mode it logs `debug!("skipped bad request")` and loops (`rpc.rs:1665-1682`) with no callback, event or counter. `IrohProtocol::new` takes `impl Into<Handler>`, so the ALPN cannot be an `IrohProtocol` if it counts strikes. It implements `iroh::protocol::ProtocolHandler` directly — the shape the two existing hand-rolled ALPNs already use (`protocol/reshare_write.rs:210`, `protocol/entitlement_claim.rs:401`) — and loops over `irpc::rpc::read_request_raw`, which returns `ReadRequestError::{MaxSizeExceeded, Malformed, DecodeFailed}` per bad frame while leaving the connection open and hands back the request's raw streams. That loop also owns the semaphore and spawns long-lived `server_streaming` handlers, because `Handler::handle_connection` awaits each handler before it reads the next request (`rpc.rs:1637-1662`).
  3. **FRAME-1 and the strike counter must not fight.** FRAME-1 exists so an older server tolerates variants a newer client appends; those arrive as `DecodeFailed`, which is what a naive strike counter punishes. So the budget counts **malformed and oversize frames and rejected capabilities**, and counts decode failures in a separate, much larger budget that only closes a connection on sustained garbage — because at the framing layer an unknown discriminant and corruption are the same `postcard::Error`.

  A single capability-envelope dispatcher stays, as a function in that loop rather than an `irpc` wrapper, so no future append-only variant can omit the gate.

- **Spike gate (widened).** A one-day throwaway spike (prototype 11 of R5 § 7.4) precedes rung 3. It must build the custom `read_request_raw` loop with the strike budget and a semaphore acquired before each read and shared across connections, and measure the frame-buffer exposure and the decode cost at 16 MiB against capability-verification cost. **Falsification trigger:** if the measured `permits × 16 MiB` exposure is unacceptable, or decode cost at the cap dominates verification cost, or any request type cannot carry its proof in its first message without contortions, switch to hand-rolled postcard framing with a fixed capability header parsed first — which is also the only way to cap the frame below 16 MiB.
- **Wire freeze (Q3, final).** Iterate on `/kinhive/space/0`. Wire v1 freezes at the first release deployed beyond the owner's own hosts; at that point cut `/kinhive/space/1` with a clean 0-indexed request enum. Postcard discriminants are positional, so variants shipped on a frozen ALPN become permanent tombstones when retired. A wire commitment is distinct from a crate 1.0; the crate API stays unstable.
- **Name and placement (Q4, final).** `kinhive-protocol` at `packages/protocol`, alongside `packages/backend` and `packages/web`.
- **Existing ALPNs (Q5, final).** Left unchanged; `entitlement_claim` is deleted at R5 Phase 5 after mint-on-claim lands here, `reshare_write` at Phase 5 together with `ShareMode::Write`.
- **Catalog (Q6, final).** Story 98's per-peer catalog (#212) becomes a Space ALPN request; its wire design waits for the skeleton built here.
- **Dual `irpc`.** A direct `irpc = "1"` coexists with `irpc 0.17.0` pulled by `iroh-blobs 0.103.1`, `iroh-docs 0.101.0` and `iroh-gossip 0.101.0`. Accepted: no `irpc` type crosses between them; the cost is compile time and binary size. The crate itself depends on neither `iroh-docs` nor `iroh-blobs`, so the duplicate `irpc 0.17` stays in the app's build only.
- **Spec-link audit choice.** `scripts/check-spec-links.sh` gains `PROTOCOL_TESTS="packages/protocol/tests"` and scans it the way it scans `packages/backend/tests`. `packages/protocol/src` is **not** added to that loop: the loop requires every scanned `.rs` file to contain `Spec:`, which every non-test module would fail. Backend `src/` unit tests are not scanned today either, so protocol `src/` follows the same rule.
- **Wire spec location.** `packages/protocol/WIRE.md`, used consistently throughout.

## Structure

- Dependency direction: app (`kinhive-backend`) → `kinhive-protocol` → upstream (`irpc 1.x`, `iroh`, `postcard`, `serde`). Never the reverse.
- The crate never imports `axum`, `rusqlite`, `iroh-docs`, `iroh-blobs`, `irpc 0.17` or the app's `domain`. Storage and policy enter through `CapabilityVerifier` and `MintPolicy` traits implemented in the app; hashes and ids cross as `[u8; 32]`.
- The existing app module `packages/backend/src/protocol/` (`claim_locks.rs`, `entitlement_claim.rs`, `mod.rs`, `reshare_write.rs`) is the app's current ALPN surface and is unrelated to the new crate; it is not renamed or moved. Its `ProtocolHandler` impls are the pattern the Space ALPN follows.
- Crate modules: `id` (`SpaceId`, `SpaceCapability`), `capability` (`Capability`, `CapabilityVerifier`, `MintPolicy`), `bounded` (`BoundedBytes`, `BoundedVec`), `space` (`SpaceRequest`, `MintRequest`, `CapabilityEnvelope`, `StrikeBudget`, the accept loop), `blob_gate` (`SessionCapabilityCache`, `BlobGate`).
- The app mounts the ALPN on its iroh router (`packages/backend/src/startup.rs:236-258`, the `IrohRouter::builder` chain that already accepts blobs, gossip, docs and the two hand-rolled ALPNs) and lists it in `IROH_ALPNS` and the `AuthHook` managed list (`packages/backend/src/auth.rs:42`, consumed by `:83`).

```mermaid
flowchart LR
    subgraph app [kinhive-backend AGPL-3.0-only]
        startup[startup router]
        authhook[auth AuthHook and IROH_ALPNS]
        impls[CapabilityVerifier and MintPolicy impls]
        oldalpn[protocol module entitlement-claim and reshare-write]
    end
    subgraph crate [kinhive-protocol MIT OR Apache-2.0 publish false]
        ids[id SpaceId and SpaceCapability]
        cap[capability]
        bounded[bounded types]
        space[space accept loop and envelope]
        gate[blob_gate and session cache]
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
- Logic: implement the accept loop over `irpc::rpc::read_request_raw` with the strike budget, the separate decode-failure budget and a concurrency semaphore; serve one `server_streaming` subscription and one `rpc` fetch through it; verify the proof before the first response byte; measure (a) resident memory at the semaphore's limit, (b) postcard decode cost at 16 MiB, (c) capability-verification cost, (d) what `ReadRequestError` variant an unknown enum discriminant actually produces.
- Completion: numbers recorded on issue #374. Gate: if the falsification trigger in § Approach fires, stop and replace Task 6's framing with hand-rolled postcard and a fixed capability header parsed first; otherwise proceed.

### Rung 1 — in-app

**Task 1 — `SpaceId` and `SpaceCapability` newtypes.**

- Responsibility: R1.
- Files: `packages/backend/src/domain/space.rs` (field at `:24`, `use iroh_docs::CapabilityKind` at `:15`, doc link at `:4`) plus the files carrying `NamespaceId` today: `services/share_service.rs`, `fs/watcher.rs`, `sync/progress.rs`, `services/peer_service.rs`, `services/reshare_service.rs`, `handlers/join_pipeline.rs`, `startup.rs`, `services/invite_service.rs`, `services/blob_reclaim.rs`, `handlers/tickets.rs`, `handlers/peer_api.rs`, `handlers/entitlements.rs` (46 occurrences on 46 lines across 13 `.rs` files, plus 4 more in `fs/README.md` and `sync/README.md`, which also have to stop naming `NamespaceId`), and the 10 integration test files that construct one (`api_grants.rs`, `joiner_restart.rs`, `api_share_purge.rs`, `space_removal_restart.rs`, `reshare_write_forward.rs`, `read_only_source.rs`, `blob_auth_security.rs`, `api_shares.rs`, `api_authorization.rs`, `common/three_peer.rs` — 26 occurrences).
- Signatures: `pub struct SpaceId([u8; 32]);` with `to_bytes`, `from_bytes`, `Display` and `FromStr` matching the hex form handlers serialise today; `pub enum SpaceCapability { Read, Write }`. Conversions to and from `iroh_docs::NamespaceId` and `iroh_docs::CapabilityKind` live in the app, at the `iroh-docs` boundary, not in `domain/`.
- Logic: the inner type is `[u8; 32]`, not `NamespaceId`. `NamespaceId` is itself `pub struct NamespaceId([u8; 32])` (`iroh-docs-0.101.0/src/keys.rs:349`), so no information is lost; and holding it directly would put `iroh-docs` — and transitively `irpc 0.17` — into `domain/` and then into the crate, which is exactly the dependency Task 3 rejects for `CapabilityKind`. The orphan rule forbids the app from writing `impl From<NamespaceId> for SpaceId` once `SpaceId` is in the crate, so the conversion helpers are free functions or inherent methods on the app side from the start. Rewrite the `:4` doc link so it no longer names `iroh_docs::NamespaceId`; the rung 1 gate is "no `iroh_docs` in `domain/`", and a doc link is a match.
- Completion: `cargo check --tests` clean; the backend test suite green; OpenAPI output byte-identical; `grep -rn 'iroh_docs' packages/backend/src/domain/` returns nothing.

**Task 2 — Break the `domain` cycle.**

- Responsibility: R2.
- Files: `packages/backend/src/domain/space.rs:43-56` (remove `to_api_share`), `packages/backend/src/api_types.rs` (add `impl From<&Space> for Share`, including the `ShareCapability::{Write,Read}` mapping currently at `domain/space.rs:53-54`), `packages/backend/src/handlers/shares.rs:39` (`.map(Share::from)`), `packages/backend/src/domain/event_emitter.rs` moved under `packages/backend/src/store/` with its imports at `:5`, `:6`, `:129` and every `use` site updated — including `packages/backend/src/lib.rs:42` (`pub use domain::event_emitter;`). 17 integration test files reach the module — 9 through that re-export (`kinhive_backend::event_emitter`), 8 through `kinhive_backend::domain::event_emitter` — so both paths have to keep resolving.
- Completion: `grep -rnE 'crate::(handlers|api_types|store)' packages/backend/src/domain/ | grep -v '^[^:]*:[0-9]*: *//'` returns nothing — the filter drops the rustdoc link at `domain/space.rs:20`, which is a comment, not an import; `cargo check --tests` clean.

### Rung 2 — the crate

**Task 3 — Create `kinhive-protocol`.**

- Responsibility: R3.
- Files: `packages/protocol/Cargo.toml`, `packages/protocol/LICENSE-MIT`, `packages/protocol/LICENSE-APACHE`, `packages/protocol/src/lib.rs`, `packages/protocol/WIRE.md` (stub naming the ALPN and FRAME-1), root `Cargo.toml:1-4` (`members` gains `"packages/protocol"`), `packages/backend/Cargo.toml` (path dependency).
- Signatures: `[package] name = "kinhive-protocol"`, `version = "0.0.0"`, `license = "MIT OR Apache-2.0"`, `publish = false`.
- Logic: move `SpaceId` and `SpaceCapability` into `kinhive_protocol::id`; the app re-imports them and keeps the `iroh-docs` conversions on its side. The crate depends on `irpc 1.x`, `iroh`, `postcard`, `serde` and `hex` only: `SpaceId`'s `Display`/`FromStr` is the hex form `NamespaceId` prints today (`iroh-docs-0.101.0/src/keys.rs:193-197`), and the backend has no direct `hex` dependency to borrow.
- Completion: `cargo check --workspace --tests` clean; `cargo tree -p kinhive-protocol` shows no `axum`, `rusqlite`, `kinhive-backend`, `iroh-docs`, `iroh-blobs`, `irpc 0.17` or `irpc-derive 0.17`.

**Task 4a — Workflow widening, before Task 3.**

- Responsibility: R4.
- Files: `.github/workflows/ci.yml:332,344,520` and `.github/workflows/compile-check.yml:91` — `--workspace` in place of `--manifest-path packages/backend/Cargo.toml` on the `cargo clippy`, `cargo nextest` and `cargo check` lines, keeping `-p kinhive-backend` where a named test binary is selected. The `cargo fmt` lines (`ci.yml:80,330`, `lefthook.yml:49`) need no edit: `cargo fmt` has no `--workspace` flag (`error: unexpected argument '--workspace' found` on cargo 1.99.1), and its `--all` already formats every workspace member and their path dependencies.
- Logic: with one workspace member today this is a no-op, so it can land first and closes the window in which CI on `main` skips the new crate. The pushing identity carries `workflows: write`, so a worker pushes it; a `refusing to allow a GitHub App to create or update workflow` refusal is the only signal that hands the diff to the owner.
- Completion: the diff is applied and a probe commit touching `packages/protocol/src/` runs clippy and nextest over it.

**Task 4b — Plumbing, same commit as Task 3.**

- Responsibility: R4.
- Files and edits:
  - `packages/backend/Dockerfile:8-17` — the dependency-caching stage also copies `packages/protocol/Cargo.toml` and writes a dummy `packages/protocol/src/lib.rs`; cargo parses every workspace member manifest, so without it the image build fails outright.
  - `packages/backend/Dockerfile:18-25` — the real-source stage needs three more steps, because it copies only `packages/backend/src` and touches only backend files: remove `packages/protocol/src` after the dummy build, `COPY packages/protocol/src packages/protocol/src`, and `touch packages/protocol/src/lib.rs` before the second `cargo build`. Without the copy the backend fails to resolve `kinhive_protocol::id::SpaceId`; without the `touch` cargo links the stale dummy.
  - `scripts/ci-changed-scopes.sh:38-43` — `touches_backend()` adds `packages/protocol/*`. `touches_generated()` (`:53-60`) already matches `*/Cargo.toml`; no change there.
  - `scripts/tests/ci-changed-scopes.test.sh` (cases at `:35,40,47,79-81`) — add a `packages/protocol/src/lib.rs` case asserting `backend=true`, next to the `packages/backend/src/lib.rs` one.
  - `lefthook.yml:37` and `:44` — the `backend-unit-tests` and `rust-checks` globs cover `packages/protocol/**/*.rs`; `:49` and `:52` switch to `cargo fmt --all` and `cargo clippy --workspace --tests -- -D warnings`. (`:32` and `:39` are eslint's `stage_fixed` and a `fail_text`, not globs.)
  - `package.json` — `test:backend`, `test:backend:fast`, `test:backend:integ` and `scripts/test-backend-related.sh` all pin `--manifest-path packages/backend/Cargo.toml`, so the crate's own tests would never run in the hook or in `pnpm test:backend`. Switch them to `--workspace`, keeping `-p kinhive-backend` where a named test binary is selected.
  - `scripts/hooks/commitmsg-spdd-instruction-gate.sh:38` — pattern adds `packages/protocol/src/` and `packages/protocol/tests/`; `:115` adds `'packages/protocol/src/'` to the behaviour-change diff.
  - `scripts/check-spec-links.sh:27-28` — add `PROTOCOL_TESTS="packages/protocol/tests"` and scan it with the same loop as `packages/backend/tests`, guarded by `[ -d "$PROTOCOL_TESTS" ]`: the unguarded loop keeps the literal glob when the directory is absent and exits 1, which would fail `pnpm check:spec-links` on every branch between Task 3 and the first protocol test. Not `packages/protocol/src`: that loop requires `Spec:` in every scanned file.
- No change needed: `scripts/hooks/advisory-spdd-lint.sh` has no source-path globs; a `packages/protocol/` path containing `sync|auth|entitlement|cedar|ticket|permission` fires its advisory as designed. `scripts/check-spec-paths.sh:101` already accepts `packages/*`.
- Completion: Docker image builds; the classifier test passes with the new case; `pnpm test:backend` runs the crate's tests; a probe commit staging `packages/protocol/src/` without `Story:` is rejected by the commit-msg gate.

### Rung 3 — Space ALPN

**Task 5 — Capability type and verifier.**

- Responsibility: R5.
- Files: `packages/protocol/src/capability.rs`, app impls in `packages/backend/src/services/`.
- Signatures: `pub struct Capability { space: SpaceId, kind: SpaceCapability, /* proof fields, bounded */ }`; `pub trait CapabilityVerifier { async fn verify(&self, cap: &Capability, peer: &iroh::PublicKey) -> Result<Verified, CapabilityError>; }`; `pub trait MintPolicy { async fn may_mint(&self, space: &SpaceId, peer: &iroh::PublicKey, kind: SpaceCapability) -> bool; }`.
- Logic: the traits are async from the start. The lookups they wrap are async — `projected_peer_grants_for_node(..).await` (`blob_auth.rs:343`) and the `SqliteTicketStore` API — and a sync trait implemented inside a runtime ends up in `block_on` (panics) or `block_in_place`. The crate is generic over `V: CapabilityVerifier` rather than `dyn`, so RPITIT suffices; if a `dyn` boundary is ever needed, the methods return boxed futures instead.
- Completion: unit tests for accept, wrong space, wrong peer, insufficient kind.

**Task 6 — Space ALPN session.**

- Responsibility: R6.
- Files: `packages/protocol/src/bounded.rs`, `packages/protocol/src/space.rs`, `packages/backend/src/startup.rs` (router mount in the `IrohRouter::builder` chain at `:236-258`), `packages/backend/src/auth.rs:42,83`.
- Signatures: `pub const SPACE_ALPN: &[u8] = b"/kinhive/space/0";` `pub struct BoundedBytes<const MAX: usize>(Vec<u8>);` and `BoundedVec<T, const MAX: usize>` with `Deserialize` impls that reject a length prefix above `MAX` before allocating; `#[rpc_requests(message = …)] pub enum SpaceRequest { Mint(MintRequest) }` — append-only, every future capability-bearing variant carries `Capability` as its first field; `pub struct CapabilityEnvelope<V: CapabilityVerifier, M: MintPolicy>`; `pub struct StrikeBudget`; `pub struct SpaceProtocol<…>` implementing `iroh::protocol::ProtocolHandler`.
- Logic:
  1. `SpaceProtocol::accept` loops over `irpc::rpc::read_request_raw`, the variant of `read_request` that returns the request's raw streams and still surfaces `ReadRequestError` per bad frame. It does not use `Handler` or `IrohProtocol`: neither exposes a strike counter, and `IrohProtocol::new` only accepts `impl Into<Handler>`. The cost is that `read_request_raw` creates no request span and drops the client's span context — record it, it is a tracing regression against `Handler`.
  2. A `Semaphore` bounds frame allocation, and it is acquired **before** `read_request_raw`, not around the handler: the `vec![0; size]` happens inside the read (`rpc.rs:1911`), so a permit taken afterwards has already been paid for. It is shared across connections — `ProtocolHandler::accept` runs one sequential loop per connection, so a per-connection semaphore bounds nothing — which puts the ceiling for the whole ALPN at `permits × 16 MiB`. `Handler::handle_connection` awaits each handler before reading the next request, so a long-lived `server_streaming` handler must be spawned; the semaphore, not the loop, is what bounds allocation.
  3. `StrikeBudget` counts malformed and oversize frames and rejected capabilities; above the limit the connection is closed with an application code ≥ 16. Decode failures are counted separately against a much larger budget, because FRAME-1 makes an unknown discriminant and corruption the same `postcard::Error` at the framing layer — a v1.1 client probing a v1.0 server must not be disconnected for it.
  4. `CapabilityEnvelope` classifies each request: `Mint` is ticket-authenticated and is the only variant allowed as a stream's first message without a capability; every other variant carries `Capability` first and is verified before its handler body runs. No handler is reachable around the envelope.
  5. Application error codes start at 16.
  6. The ALPN is fail-closed from its first release. There is no "shadow mode" on this surface: `/kinhive/space/0` has no current gate to shadow, and `AuthHook` defaults to `AuthMode::Open` (`auth.rs:73-75`), so a log-and-allow default would be an open network surface. Shadow mode in this Canvas means only Task 7's blob gate comparing itself against `blob_auth.rs`.
  7. `SPACE_ALPN` is added to `IROH_ALPNS` and the `AuthHook` managed list.
- Completion: tests prove a `server_streaming` subscription sends nothing before the proof is verified; N malformed frames close the connection; an unknown-variant frame does not consume the strike budget; a rejected capability reaches no handler; the semaphore caps concurrent in-flight requests.

```mermaid
sequenceDiagram
    participant C as Client host-a
    participant R as iroh router host-b
    participant S as SpaceProtocol accept loop
    participant E as CapabilityEnvelope
    participant V as CapabilityVerifier / MintPolicy
    participant H as Mint handler
    C->>R: open stream on space 0 ALPN
    R->>S: accept connection
    C->>S: Mint with ticket (first request)
    S->>S: acquire semaphore permit
    alt frame malformed or oversize
        S->>S: record strike
        S-->>C: reset stream, close above budget
    else frame decoded
        S->>E: dispatch request
        E->>V: verify ticket and peer
        alt rejected
            V-->>E: error
            E->>S: record strike
            E-->>C: error code 16 or above
        else verified
            V-->>E: ok
            E->>H: mint capability
            H-->>C: capability
            S->>S: cache capability for peer
        end
    end
```

**Task 7 — Blob gate moved in, in shadow.**

- Responsibility: R7.
- Files: `packages/protocol/src/blob_gate.rs`, app wiring alongside the current blob gates (`packages/backend/src/blob_auth.rs`).
- Logic: blob requests arrive on the `iroh-blobs` ALPN — a different connection from the Space ALPN — so the capability must be carried across. `SessionCapabilityCache` is keyed by `EndpointId` and populated by the Space ALPN after a successful mint or verification; entries carry a TTL, are evicted when the Space-ALPN connection closes, and are dropped on a revocation event. `BlobGate::allow(peer, hash_bytes: &[u8; 32])` takes bytes, not `iroh_blobs::Hash`, so the crate gains no `iroh-blobs` dependency; the app converts at the boundary. The gate runs in shadow next to `blob_auth.rs`, logs every disagreement, and becomes authoritative only after a three-peer run (Story 70, #185) shows full agreement.
- Completion: shadow-agreement test on the three-peer harness passes with zero disagreements; a test proves a cache entry stops authorizing after the connection closes and after the TTL.

### Docs and specs

**Task 8 — Wire spec and normative statements.**

- Responsibility: R8.
- Files: `packages/protocol/WIRE.md`, `specs/authorization.md`, `specs/space-identity.md`.
- Logic: `WIRE.md` gets framing (length-prefixed postcard, one QUIC stream pair per request, the 16 MiB frame ceiling and the concurrency bound), ALPN `/kinhive/space/0`, FRAME-1 as a normative rule including the decode-failure tolerance, the proof-in-first-request rule, the error-code range 16+. `specs/authorization.md` gains, under `§ Space Protocol Capability Gate` (following `§ Defence-in-Depth Layers`), a statement with a stable ID — **AUTH-044**, the next free number after AUTH-041/AUTH-043 on `main`; the rule was recorded as P-CAP-09 in the R5 analysis, which is not a spec ID — stating that the Space ALPN decides before it sends any payload: no head, no page and no blob byte goes out before the proof is verified, bound to Task 6's and Task 5's tests. `specs/space-identity.md` § Space Is the Core Domain Unit uses `SpaceId` where it says `NamespaceId`.
- Completion: `pnpm check:spec-links` passes with the new bound test.

## Norms

- Rust: `cargo fmt`, `cargo clippy --workspace --tests -- -D warnings`; errors via typed error enums in the crate, no panics on peer input.
- Tests: `cargo nextest` with `--test-threads 2` locally; every test that proves a spec statement carries `/// Spec: specs/<file>.md § "<heading>"`.
- Comments describe current behaviour; no history narration.
- Generated OpenAPI artifacts are regenerated if any endpoint type changes (rung 1 must not change them).
- Commits: implementation commits carry `SPDD: full`, `Story: #374`, `Instructions-Read:`; never `--no-verify`.

## Safeguards

- `kinhive-protocol` never imports `axum`, `rusqlite`, `iroh-docs`, `iroh-blobs` or the app's `domain`; arrows point app → protocol → upstream only.
- No `irpc` type crosses into `iroh-blobs` or `iroh-docs`; no `iroh` hash or namespace id crosses into the crate as anything but `[u8; 32]`.
- The request enum is append-only; a retired variant stays as a reserved tag forever.
- No payload byte leaves the Space ALPN before the proof is verified, and the ALPN is fail-closed from its first release.
- The 16 MiB frame allocation is a floor, not a bound: the exposure is `permits × 16 MiB`, and the only thing that keeps it finite is a semaphore acquired before each read and shared across connections. Bounded types are amplification defence, not an allocation cap.
- The strike budget never punishes a decode failure at the same rate as a malformed frame, or FRAME-1 stops working.
- One capability-envelope dispatcher; no handler is reachable around it.
- `publish = false` stays until a second real consumer exists and the owner decides publication.
- `/kinhive/space/0` is pre-release; `/kinhive/space/1` is cut only at the freeze point, with a clean 0-indexed enum.
- `/kinhive/entitlement-claim/1` and `/kinhive/reshare-write/1` are not touched before their fold.
- The spike gate's falsification trigger is honoured before Task 6 starts.
- The blob gate is not authoritative before shadow agreement is proven; the Space ALPN itself is never in shadow.
- No infrastructure identifiers in any artifact; use `host-a`/`host-b`.
- The implementation commits carry `Story: #374`; this Canvas lands as a docs-only commit.

## Cross-section consistency check

| Entity                 | Structure                   | Operations | Requirement |
| ---------------------- | --------------------------- | ---------- | ----------- |
| SpaceId                | id module                   | 1, 3       | R1, R3      |
| SpaceCapability        | id module                   | 1, 3       | R1, R3      |
| Space / Share          | app, `From` conversion      | 2          | R2          |
| Capability             | capability module           | 5          | R5          |
| CapabilityVerifier     | capability module, app impl | 5, 6       | R5, R6      |
| MintPolicy             | capability module, app impl | 5, 6       | R5, R6      |
| SpaceRequest / Mint    | space module                | 6          | R6          |
| BoundedBytes / Vec     | bounded module              | 6          | R6          |
| CapabilityEnvelope     | space module                | 6          | R6          |
| StrikeBudget           | space module                | 6          | R6          |
| SpaceProtocol          | space module, router mount  | 6          | R6          |
| SessionCapabilityCache | blob_gate module            | 7          | R7          |
| BlobGate               | blob_gate module            | 7          | R7          |

| Task | Requirement |
| ---- | ----------- |
| 0    | R6 (gate)   |
| 1    | R1          |
| 2    | R2          |
| 3    | R3          |
| 4a   | R4          |
| 4b   | R4          |
| 5    | R5          |
| 6    | R6          |
| 7    | R7          |
| 8    | R8          |
