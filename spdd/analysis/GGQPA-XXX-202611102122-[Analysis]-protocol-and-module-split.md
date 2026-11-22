# [Analysis] Own Space protocol vs the iroh library stack, and splitting kinhive into reusable subprojects

Model: claude-opus-5.5 · Provider: copilot · Rev: d6cc5be

## Status

- State: Active
- Readiness: Canvas-ready for rungs 1–3. All six owner decisions are answered (2026-11-11) and recorded under § Owner decisions; the Canvas is `spdd/prompt/GH-374-202611111117-[Feat]-protocol-crate-and-space-alpn.md`. Still open before those rungs can land: R5 Phase 0 must be done, and the one-day framing spike named in § A.2.6 gates rung 3 — widened to build the custom `read_request_raw` loop with strike counting and a concurrency semaphore, since those are the risky parts of Q2. Rungs 4–6 stay out of that Canvas. The compile-time numbers in § B.5 remain `not verified` until the recipe there is run on a warm target.
- Source: owner request 2026-11-10 (Discord); builds on `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md` (R5, candidate D confirmed) and `spdd/analysis/GGQPA-XXX-202605030950-[Analysis]-backend-crate-splitting-postponed.md`

## Contents

- [0. Scope and conventions](#0-scope-and-conventions)
- [A. Own protocol vs iroh libraries](#a-own-protocol-vs-iroh-libraries)
- [B. Splitting kinhive into reusable subprojects](#b-splitting-kinhive-into-reusable-subprojects)
- [Owner decisions](#owner-decisions)
- [Growth laws](#growth-laws)
- [Not verified](#not-verified)
- [Evidence index](#evidence-index)

## 0. Scope and conventions

- Candidate D (R5 § 6.5) is settled and not re-litigated. This document answers the build-vs-adopt questions D left open and the crate split it implies.
- R5 names the crate `kinhive-protocol` and the ALPN `/kinhive/space/1`. The product is now kinhive and today's ALPNs use the `/kinhive/` prefix (`packages/backend/src/protocol/entitlement_claim.rs:49`, `reshare_write.rs:32`). This document uses **`kinhive-protocol`** as the working name and keeps R5's caveat that the public API uses neutral terms (collection, namespace). The final crate name is owner decision 4.
- All `file:line` references are on `origin/main` at `d6cc5be`, relative to `packages/backend/` unless they start with another top-level directory.
- Every crates.io and irpc fact was checked in this run against the published crate source (`irpc-1.0.0.crate`, `irpc-derive-1.0.0.crate`) or the crates.io API; the blog post was used only as a list of claims to check.
- No number in this document is a target. Measured numbers say how they were measured; the rest are labelled `not verified` with a recipe.

---

## A. Own protocol vs iroh libraries

### A.1 Layering map

| Layer                         | Owner under D                                       | In the tree today (`Cargo.lock`, `Cargo.toml`)                                                                                                                         | After D (R5 Phase 5)                                     |
| ----------------------------- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| QUIC transport, TLS, ALPN     | iroh upstream                                       | `iroh 1.4.1` (direct)                                                                                                                                                  | unchanged; `iroh 1.x`                                    |
| Relay and discovery           | iroh upstream                                       | `iroh-relay 1.4.1`, `iroh-dns 1.4.1` (transitive)                                                                                                                      | unchanged                                                |
| Connection pre-filter         | app (`AuthHook`)                                    | `auth.rs:54` `AuthHook`, managed list `IROH_ALPNS = [DOCS, BLOBS, GOSSIP]` (`auth.rs:42`)                                                                              | managed list = blobs + Space ALPN                        |
| Blob transfer                 | iroh upstream (`iroh-blobs`), ciphertext only       | `iroh-blobs 0.103.1` (direct)                                                                                                                                          | `iroh-blobs ≥ 0.104` (R5 Phase 5)                        |
| Blob gate per (Space, hash)   | kinhive-protocol                                    | app: `blob_auth.rs` (774 lines), keyed by ticket store (`crate::ticket_store`)                                                                                         | protocol crate, keyed by session capability              |
| Manifest / sync               | kinhive-protocol                                    | `iroh-docs 0.101.0` + `iroh-gossip 0.101.0` (direct); gossip only spawned and routed (`startup.rs:184`, `startup.rs:241`)                                              | protocol crate manifest log; docs and gossip removed     |
| RPC framing on the Space ALPN | `irpc` (recommended, § A.2) inside kinhive-protocol | `irpc 0.17.0` transitive only (required by blobs/docs/gossip); own ALPNs use `read_to_end` + `serde_json` (`entitlement_claim.rs:400-409`, `reshare_write.rs:220-232`) | `irpc 1.x` direct, inside the protocol crate only        |
| Capability mint / verify      | kinhive-protocol (format) + app (mint policy)       | none; authority is grants + Cedar (`domain/ticket_policy.rs`, `cedar_policy`)                                                                                          | protocol crate verifies; app owns mint rules (R5 § 6.10) |
| Event store                   | app                                                 | `store/event_store.rs` (486 lines), `rusqlite 0.39`                                                                                                                    | app; gains capability/epoch events                       |
| App HTTP                      | app                                                 | `axum 0.8.8`, `handlers/`, `routes.rs`                                                                                                                                 | app                                                      |

```mermaid
flowchart TB
  subgraph APP["kinhive-backend (app, AGPL)"]
    HTTP["HTTP API - axum handlers, routes"]
    SVC["services - share, invite, peer, reshare"]
    ES["event store + projections - rusqlite"]
    POL["mint policy - typed rules or reduced Cedar"]
    FS["fs watcher, reconciler, name policy"]
    HOOK["AuthHook pre-filter"]
  end
  subgraph PROTO["kinhive-protocol (workspace crate)"]
    CAP["capability mint and verify"]
    MAN["manifest log - signed heads, encrypted pages"]
    KEY["key service - epochs, wrapping, release"]
    SESS["Space ALPN session"]
    GATE["blob gate per collection and hash"]
  end
  IRPC["irpc 1.x - framing only"]
  BLOBS["iroh-blobs - ciphertext transport"]
  IROH["iroh 1.x Endpoint - QUIC, relay, discovery, router"]
  HTTP --> SVC
  SVC --> ES
  SVC --> POL
  SVC --> SESS
  FS --> MAN
  POL --> CAP
  SESS --> CAP
  SESS --> MAN
  SESS --> KEY
  SESS --> IRPC
  GATE --> CAP
  GATE --> BLOBS
  IRPC --> IROH
  BLOBS --> IROH
  HOOK --> IROH
```

Dependency direction rule: arrows point only from app to protocol and from protocol to upstream. The protocol crate never imports `axum`, `rusqlite` or the app's `domain` (R5 § 6.5.1 "no dependency on the app's HTTP or storage layers"). Storage enters the protocol crate through traits the app implements (§ B.1).

**Recommendation A.1:** adopt this map as the Phase 1 boundary. Evidence it is not yet true: `domain/space.rs:24` stores `iroh_docs::NamespaceId`, and 16 source files import `iroh_docs`, 10 import `iroh_blobs`, 2 import `iroh_gossip` (grep count on `src/`, this run).

### A.2 RPC framing for the Space ALPN (R5 § 7.4 prototype 11)

#### A.2.1 Verified irpc 1.0.0 facts

`irpc 1.0.0`, published 2026-11-09, licence `Apache-2.0/MIT` (crates.io API). Checked against the crate source:

| Claim (from the 1.0 post)                                                   | Verified                                                                                                                                                                                                                                                                                        | Where                                                      |
| --------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `#[rpc_requests(message = …)]` on an enum                                   | Yes. The derive rejects non-enums.                                                                                                                                                                                                                                                              | `irpc-derive/src/lib.rs:30,58`; `irpc/src/lib.rs:106`      |
| Interaction matrix                                                          | `notify`, `notify_streaming`, `rpc`, `client_streaming`, `server_streaming`, `bidi_streaming` all exist on `Client`.                                                                                                                                                                            | `lib.rs:689,726,759,816,874`                               |
| `rpc::Handler` with `sequential`, `raw`, `from_sender`, `skip_bad_requests` | Yes, all four.                                                                                                                                                                                                                                                                                  | `rpc.rs:1597,1629,1689,1704`                               |
| `iroh::IrohProtocol` router adapter                                         | Yes: `IrohProtocol<S>` implements iroh's `ProtocolHandler`.                                                                                                                                                                                                                                     | `rpc/iroh_impl.rs:143-157`                                 |
| `rpc::MAX_MESSAGE_SIZE`                                                     | `16 MiB` (`1024 * 1024 * 16`), applied to requests and channel messages in both directions.                                                                                                                                                                                                     | `rpc.rs:149`                                               |
| Length-prefixed postcard framing                                            | Yes: `postcard` is the codec (`rpc` feature), each request and message is a framed postcard value; one QUIC stream pair per request.                                                                                                                                                            | `Cargo.toml [features] rpc`; `rpc.rs` module docs          |
| Cancellation-safe mpsc sends                                                | Yes, with a nuance: each mpsc frame carries a trailing marker byte. A cancelled partial send is completed by the next send with the "aborted" marker; the receiver drops that message and the stream survives. A peer on an older irpc ignores the byte and **delivers** the cancelled message. | `rpc.rs` module docs, § "Channel messages"                 |
| Error split                                                                 | `SendError::{ReceiverClosed, Rpc{…}}` and `RpcSendError::{MaxSizeExceeded, EncodeFailed, Remote{code}, ConnectionClosed{close}, Closed, ConnectionFailed}`. A stream stop with code 0 maps to `ReceiverClosed`, any other code to `Remote`.                                                     | `channel.rs:33-90`; `rpc.rs:458-481`                       |
| Tracing spans keyed by QUIC stream id                                       | Yes: the default `Service::new_request_span` is `debug_span!("request", req = req_id)` with `req_id = stream.id().index()`; spans propagate from client to server.                                                                                                                              | `lib.rs:433-434`; `rpc.rs:800,1783`; `span_propagation.rs` |
| Error-code space                                                            | irpc reserves codes 0–15; applications use 16 and up. irpc does not check this.                                                                                                                                                                                                                 | `rpc.rs` module docs, § "Error codes"                      |
| Bad requests                                                                | A request that is oversize or does not decode resets its streams with `RequestMaxSizeExceeded` / `RequestDecodeFailed`; by default the handler then **closes the connection**. `skip_bad_requests(true)` keeps the connection and reads the next request.                                       | `rpc.rs` module docs, § "Bad requests"; `rpc.rs:1621-1632` |

Not claimed and not found: any authorization hook. irpc decodes the full request before the handler sees it.

#### A.2.2 Rule: `skip_bad_requests` is a birth-time decision

**FRAME-1 (proposed):** the first released Space ALPN server MUST enable `skip_bad_requests(true)`, and every request enum MUST only append variants.

Why: an old server with the default closes the whole connection when it meets a request variant it cannot decode (`rpc.rs` § "Bad requests"). A new client can only rely on "the old server rejects the unknown request and keeps serving" if every server in the field was born with the flag. Peers already deployed cannot acquire it later, so missing it in v1 forces either an ALPN bump (`/kinhive/space/2`) or version negotiation for every later request type. Cost of the rule: a hostile peer can send undecodable requests without being disconnected; that is bounded by the per-connection request concurrency the app sets and by `AuthHook`, and a misbehaviour counter can still close the connection at the app level.

#### A.2.3 `irpc-schema`: watch item, not adoptable

crates.io lists one version, `irpc-schema 0.1.0` (2025-05-27), checked in this run. It is not a dependency candidate. If it ships a release that serves several protocols on one ALPN:

- the Space session, the catalog (Story 98, #212) and the claim exchange can share one ALPN instead of three;
- the existence-privacy fingerprint shrinks, because a scanner sees one ALPN instead of a recognisable set (R5 § 6.5.12, rung T2);
- `AuthHook`'s managed list shrinks by the same amount.

Nothing in this document depends on it. Re-check at each `irpc` minor release.

#### A.2.4 Duplicate-version cost

crates.io dependency data checked in this run: `iroh-blobs 0.103.1` and `0.104.1` require `irpc ^0.17.0`; `iroh-docs 0.101.0` requires `irpc ^0.17`; `iroh-gossip 0.101.0` requires `irpc ^0.17.0`. A direct `irpc = "1"` therefore puts `irpc 0.17.0` and `irpc 1.0.0` (plus both `irpc-derive` versions) into one build.

**Not a blocker.** Cargo allows two semver-incompatible versions; the cost is extra compile time and binary size for one crate pair, and no type crosses between them, because kinhive never passes irpc types to iroh-blobs or iroh-docs. What removes it: an `iroh-blobs` release on `irpc ^1`, since iroh-docs and iroh-gossip leave the tree at R5 Phase 5 anyway. Until then the duplicate lives only in the protocol crate's build. The extra build cost is `not verified` (recipe: `cargo tree -d -p kinhive-backend | grep irpc` after the spike, and `cargo build --timings` before/after, § B.5).

#### A.2.5 What irpc does not cover

- **Request-first.** Every stream starts with a client request. A server push (new signed heads, R5 § 6.5.3 "the owner pushes new heads") must be a `server_streaming` subscription the holder opens. That matches D's subscription model; it does not cover an owner contacting an offline holder, which stays a dial by the owner.
- **No authorization.** irpc decodes the full request (up to 16 MiB) before any handler code runs. P-CAP-09 ("decide before any payload", proposed in R5 § 5.4 and not yet normative — `specs/authorization.md` carries no `P-CAP-*` identifiers) therefore holds at the handler level only if the first request carries the capability and the handler checks it before reading any update channel or sending any response byte. The parse itself happens before authorization, and `irpc 1.0` offers no way to lower the bound: `read_request_frame` allocates `vec![0; size]` after checking only `MAX_MESSAGE_SIZE`, and `Handler` has no size setter. The lever is concurrency — a semaphore in a hand-written accept loop over `read_request_raw`, so the exposure is `permits × 16 MiB`. Bounded wrapper types cap amplification _inside_ a frame, not that allocation; only hand-rolled framing with a fixed capability header parsed first removes it.
- **Not blob transfer.** The per-(collection, hash) gate stays an `iroh-blobs` interception (`blob_auth.rs`), not an irpc protocol. iroh-blobs keeps BLAKE3 verified streaming and ranges, which carry the possession audits (R5 § 6.5.10). Replacing iroh-blobs is out of scope.

#### A.2.6 Comparison and recommendation

| Criterion                                              | `irpc 1.x`                                                                                                                                                     | Hand-rolled postcard framing                                                                                                                      |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Code volume owned by kinhive                           | Request enum + handlers. Framing, size limits, cancellation and error codes come from a 3,893-line crate (`wc -l src/*.rs`, excluding `rpc/` submodules)       | Framing, length limits, per-stream error codes, cancellation markers and tests: all owned. Today's two ALPNs are 733 lines with none of streaming |
| "No payload before the capability decision" (P-CAP-09) | Enforced by convention in the handler: the capability is a field of the first request; a shared wrapper rejects before dispatch. Needs a test per request type | Enforced by construction if the session reads a capability frame first and refuses any other frame before it. Same test burden                    |
| Cancellation on streaming sends                        | Solved and documented (marker byte), compatible with older irpc in one direction only (§ A.2.1)                                                                | Must be designed; the naive version either resets the stream (losing earlier messages) or delivers half-cancelled state                           |
| Forward compatibility                                  | Append-only enums + `skip_bad_requests` (FRAME-1); error-code range 16+ reserved for the app                                                                   | Free design (version byte, TLV); every rule is ours to write and test                                                                             |
| Dependency / ownership risk                            | 1.0 with a wire-compatibility commitment from n0, the same vendor as iroh; dual-licensed MIT/Apache; transitive today. Risk: semantics change in a 2.0         | No external risk; full maintenance cost and no outside review of the framing                                                                      |
| Parse-before-authorization surface                     | Full postcard decode of the request enum, up to 16 MiB, before the handler                                                                                     | Can be narrowed to a fixed-size capability header parsed first                                                                                    |
| Standalone wire spec (R5 § 6.5.1)                      | Must still be written, and must specify irpc's framing (or cite it) as part of the wire. irpc's 1.0 commitment makes the citation stable                       | Must be written from scratch, framing included                                                                                                    |

**Recommendation A.2: use `irpc 1.x` for the Space ALPN, inside `kinhive-protocol` only, with FRAME-1 from the first release and the capability in the first request of every stream.** The decisive points are cancellation correctness on `server_streaming` head subscriptions and the vendor's wire commitment; the parse-before-auth surface is the honest cost, and `irpc 1.0` offers no API to cap it — `read_request_frame` allocates up to `MAX_MESSAGE_SIZE` before decode and `Handler` has no size setter — so the bound is concurrency: a semaphore acquired before each read and shared across connections, for an exposure of `permits × 16 MiB`.

- Cheap first step: a one-day spike in a scratch crate (not committed) that serves one `server_streaming` head subscription and one `rpc` page fetch over a hand-written `ProtocolHandler` loop on `read_request_raw` — not `IrohProtocol`, which exposes no strike counter — with a capability check before the first response byte, measuring the request decode cost at the size cap and the resident memory at the semaphore's limit. This is prototype 11 run for real.
- Later migration cost if this is wrong: the framing sits behind the session module, so moving to hand-rolled framing is a new ALPN version and a session rewrite, not a data migration (manifests and pages are blobs, not irpc messages).
- **Falsification trigger:** the measured `permits × 16 MiB` exposure is unacceptable, or the spike shows a request type that cannot carry the capability in its first message without contortions, or decode cost at the cap dominates the capability-verification cost measured by prototype 4, or `irpc` 1.x semantics break within the protocol's first year. Any one → switch to hand-rolled framing with a fixed capability header, which is also the only way to cap the frame below 16 MiB.
- The wire spec (R5 § 7.6) states the irpc frame layout normatively and pins the irpc major version; a peer implementing it without irpc must be possible from the spec alone.

### A.3 The two existing hand-rolled ALPNs

Both are one request, one JSON response, one bi stream: `accept_bi` → `read_to_end(MAX_PAYLOAD_BYTES)` → `serde_json::from_slice` → `serde_json::to_vec` (`entitlement_claim.rs:390-409`, cap 64 KiB at `:56`; `reshare_write.rs:210-232`, cap 256 KiB at `:35`). Sizes: 460 and 273 lines (`wc -l`).

**Recommendation A.3: no re-framing before they fold.** Neither is ported to irpc or postcard on its own.

- `entitlement_claim` stays as is until R5 Phase 2 adds mint-on-claim. Mint-on-claim is then built as a request on the Space ALPN, and `/kinhive/entitlement-claim/1` is deleted when the last v1 Space is migrated or archived (Phase 5). Re-framing it first would ship a second wire version of a protocol whose semantics change one phase later.
- `reshare_write` stays as is until Phase 4 (W1 writes). Write submission is a Space ALPN request; `/kinhive/reshare-write/1` is deleted at Phase 5 together with `ShareMode::Write`.
- Interim stack: three ALPNs we own (claim, reshare-write, and from Phase 3 the Space ALPN) plus blobs/docs/gossip. JSON over `read_to_end` is acceptable in the interim because both payloads are small and capped; the security work for them stays Phase 0 (gating by `AuthHook` and grants), not framing.
- What would change this: a defect found in either protocol that needs a wire change before Phase 2. Then fix it in place (JSON, same ALPN, new field) rather than introducing a third framing.

### A.4 Migration order and what breaks

Builds on R5 § 6.13. Facts re-checked on `d6cc5be`:

- `trust-announce` and `content-announce` are already gone from `src/protocol/` (commit `3bee0fb`, "retire the inert announce capability and protocols"); #305 is still OPEN on GitHub, presumably awaiting verification. R5 § 6.5.9 rows for both files are stale.
- `space_authors` table: `store/mirror_state/migrations.rs:44`, reads at `store/mirror_state/mod.rs:611-624`, resolvers at `services/share_service.rs:1195` and `fs/watcher.rs:23`.
- Zero-byte sentinel: `fs/watcher.rs:240-248,425`, `services/share_service.rs:68`, `services/reshare_service.rs:420`, `sync/apply.rs:956-961`.
- `Space.id: iroh_docs::NamespaceId`: `domain/space.rs:24`; `NamespaceId` also keys `sync/progress.rs:51` and `fs/watcher.rs:435`.
- `services/blob_reclaim.rs` is a docs consumer in both halves: `capture_space_hashes` reads the Space's document entries (`:238-245`) and `document_hashes` enumerates every surviving document (`:278-297`), and `:228` parses `NamespaceId` out of a share id. R5 § 6.5.9 has no row for it, and neither does § A.4 step 8 — Phase 5 therefore reads as smaller than it is. Its two questions ("what does this Space reference", "what does any surviving Space reference") become manifest-log queries in the protocol crate; the staging table, the sweep and the protection rules are unchanged.
- Story 98 is #212 (OPEN, "Per-peer accessible content catalog").

| Step | Change                                                                                                                                                                                           | Breaks / touches                                                                                                                     | Cheap first step                                                        | Cost of taking it later                                                               |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| 1    | `SpaceId` newtype in the app that wraps `NamespaceId` (R5 pain 10)                                                                                                                               | `domain/space.rs:24`, `sync/progress.rs`, `fs/watcher.rs`, handlers that serialise ids. No wire change (same 32 bytes)               | Introduce the newtype with `From<NamespaceId>`; change field types only | Grows linearly with every new `NamespaceId` use; it is the precondition for steps 2–8 |
| 2    | Create `kinhive-protocol` workspace crate; move the newtype there                                                                                                                                | `Cargo.toml` workspace members; nothing on the wire                                                                                  | Empty crate with the id type and the wire-spec stub                     | None beyond step 1                                                                    |
| 3    | Close and verify #305; drop the stale R5 rows                                                                                                                                                    | Docs only                                                                                                                            | Verify card                                                             | Low; stale rows mislead later readers                                                 |
| 4    | Space ALPN skeleton on irpc (FRAME-1), behind a flag and fail-closed from its first release, with only the blob gate shadowed (R5 Phase 2); mint-on-claim as its first request                   | `AuthHook` managed list gains the Space ALPN; `startup.rs` router gains the ALPN's `ProtocolHandler`                                 | The § A.2.6 spike                                                       | A late start pushes every later step; no data cost                                    |
| 5    | Catalog (Story 98, #212) as a Space ALPN `rpc`, not a new ALPN                                                                                                                                   | None if built here; a separate ALPN now would be one more to retire                                                                  | Hold #212's wire design until step 4 exists                             | Building it as its own ALPN first costs a later retirement and a fingerprint (R5 T2)  |
| 6    | E2EE manifest for v2 Spaces (R5 Phase 3); empty files become manifest entries without a blob                                                                                                     | Zero-byte sentinel unused for v2; v1 keeps it                                                                                        | v2 behind the flag                                                      | —                                                                                     |
| 7    | W1 writes (R5 Phase 4); delete `reshare_write`                                                                                                                                                   | `ShareMode::Write`, `/kinhive/reshare-write/1`; re-identification of exported Spaces (irreversible, R5)                              | —                                                                       | R5: no cheap start                                                                    |
| 8    | Remove docs and gossip (R5 Phase 5): `IROH_ALPNS` → `[BLOBS]`, `AuthHook` manages blobs + Space; drop `space_authors`, the sentinel, `entitlement_claim`; `SpaceId` stops wrapping `NamespaceId` | `auth.rs:37-42`, `startup.rs:19-20,184-187,241`, the migrations, 16 files importing `iroh_docs`; `irpc 0.17` stays until blobs moves | —                                                                       | Each phase that keeps docs keeps its exposures (R5 F1–F3) and the duplicate irpc      |

---

## B. Splitting kinhive into reusable subprojects

### B.0 Current shape and the 2026-05 revisit conditions

Verified on `d6cc5be`: workspace with one member (`Cargo.toml`: `members = ["packages/backend"]`), crate `kinhive-backend` (49 targets per `cargo metadata --no-deps`, mostly integration tests: 47 entries in `tests/`), 25,623 lines in `src/` (`wc -l`). `Cargo.lock` resolves 538 packages. Lines per module directory: `sync/` 4,270, `services/` 3,971, `store/` 3,948, `domain/` 3,156, `fs/` 2,807, `handlers/` 2,230, `reconciler/` 990, `protocol/` 907, plus top-level files (`blob_auth.rs` 774, `startup.rs` 561, `auth.rs` 379).

| Revisit condition (2026-05)                             | Met now?                                                                                                                                                                                                                                         |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| A second backend binary or library consumer             | **Not yet in the code; met by design under D.** One extra binary exists (`health-probe`, 42 lines) and needs nothing from the library. R5 § 6.5.1 makes the backend the protocol crate's library consumer the moment the crate exists (R5 § 2.2) |
| Incremental compile time exceeds a threshold repeatedly | **Not verified.** No threshold was ever set and no measurement exists in the repo. Recipe in § B.5                                                                                                                                               |
| Team ownership requires stronger boundaries             | **Not met.** One human owner plus agent workers; the shared-checkout collisions the workers hit are file-level, not crate-level                                                                                                                  |

D changes the answer for one boundary only: the protocol crate. The other candidates still sit behind the original conditions.

### B.1 Candidate map

Import counts below are `grep -o 'crate::<module>'` per directory on `d6cc5be`; they undercount grouped `use crate::{…}` imports and are directional evidence, not a full graph (§ Not verified).

```mermaid
flowchart LR
  subgraph NOW["cheap now"]
    TP["kinhive-ticket-policy?<br/>ticket_policy.rs 849 lines<br/>deps: cedar, serde, utoipa"]
  end
  subgraph D1["R5 Phase 1-2"]
    PROTO["kinhive-protocol<br/>ids, capability, wire spec,<br/>Space ALPN, blob gate"]
  end
  subgraph LATER["only after Phase 3-5"]
    MAN["manifest + key service<br/>(inside kinhive-protocol)"]
    REC["reconciler<br/>990 lines"]
    STORE["event store"]
  end
  APP["kinhive-backend (app)<br/>handlers, services, fs, sync,<br/>store, domain, policy"]
  APP --> PROTO
  APP --> TP
  APP --> REC
  APP --> STORE
  PROTO --> MAN
  PROTO --> IRPC["irpc 1.x"]
  PROTO --> BLOBS["iroh-blobs"]
  PROTO --> IROH["iroh 1.x"]
```

| Boundary                              | What crosses it                                                                                                                                                                          | Direction                        | When                           | Buys                                                                                                                       | Costs                                                                                                                                                        |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- | ------------------------------ | -------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`kinhive-protocol`** (R5 § 6.5.1)   | id types (collection id, capability, head), a storage trait for heads/pages/grant log implemented by the app, a mint-policy trait the app implements, error enums for session and verify | app → protocol → iroh/blobs/irpc | Phase 1 (ids), grows per phase | Enforced "no app imports in the protocol"; the boundary every candidate needs (R5 pain 10); the unit a wire spec describes | Trait design up front; the app's `domain` currently reaches into `api_types` and `handlers` (`domain/space.rs:43-54`), so ids must move before anything else |
| Blob gate (`blob_auth.rs`)            | `(collection, hash)` + session capability → allow/deny                                                                                                                                   | inside protocol                  | Phase 2                        | Gate tested against the capability, not the ticket store                                                                   | Today it imports `crate::ticket_store`; it moves only once the capability verifier exists. Not a separate crate                                              |
| Manifest log + key service            | encrypted pages, signed heads, epoch keys                                                                                                                                                | inside protocol                  | Phase 3                        | —                                                                                                                          | Separate crates would split one trust boundary in two; keep as modules                                                                                       |
| `ticket_policy` (postponed candidate) | `TicketConstraint` types, Cedar evaluation; imports only `cedar_policy`, `serde`, `utoipa` (`domain/ticket_policy.rs:1-6`)                                                               | app → policy                     | cheap now, but…                | Small compile unit around Cedar                                                                                            | R5 § 6.10 reduces Cedar to the mint policy and deletes it at Phase 5 by default; extracting code slated for deletion is waste                                |
| `reconciler` (postponed candidate)    | plan types, mirror-state reads (`crate::mirror_state`, 4 imports)                                                                                                                        | app → reconciler                 | after Phase 3                  | —                                                                                                                          | Its input changes from docs entries to decrypted snapshot diffs (R5 § 6.5.9); extracting before that freezes the wrong interface                             |
| Event store (`store/event_store.rs`)  | event enum (`domain/events.rs`), SQLite                                                                                                                                                  | app                              | no                             | —                                                                                                                          | Event types are product events; generic event stores exist elsewhere                                                                                         |
| `store/`, `domain/` as crates         | —                                                                                                                                                                                        | —                                | no                             | —                                                                                                                          | `store` imports `domain` 14×, `domain` imports `store` 3× and `handlers` 2×: a cycle that a crate split would have to break first                            |
| Web (`packages/web`)                  | generated OpenAPI client                                                                                                                                                                 | already separate package         | —                              | —                                                                                                                          | Nothing reusable outside the product                                                                                                                         |

**Recommendation B.1:** one new crate, `kinhive-protocol`, drawn in R5 Phase 1 and grown per phase. Keep `ticket_policy` and `reconciler` in the app (the 2026-05 analysis was right; D adds reasons). Inside the app, break the `domain` → `handlers`/`api_types` imports (`domain/space.rs:43-54`) as part of step 1 of § A.4, because the protocol ids cannot leave a module that depends on HTTP types.

### B.2 Generic vs app policy

Extends R5 § 6.5.1; nothing there is weakened.

| Generic (may leave the app; neutral names)                                                       | App policy (never moves)                                                      |
| ------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------- |
| Collection id, holder id, capability format, verify and attenuation                              | Mint rules (who may mint what; typed constraints or reduced Cedar, R5 § 6.10) |
| Manifest log: signed heads, encrypted paged snapshot, head acceptance and equivocation detection | UI, `packages/web`, i18n                                                      |
| Key service: epochs, wrapping, release protocol                                                  | FS watcher, ignore patterns, name policy, TB-DOC-KEY path rules               |
| Session protocol on one ALPN (irpc request enum, FRAME-1)                                        | Reconciler and conflict presentation                                          |
| Blob gate for `(collection, hash)` over iroh-blobs                                               | Activity log, event store and projections                                     |
| Storage traits the embedding app implements                                                      | Invites, tickets, trust UX, Store-contract pricing and quotas                 |
| Wire spec document                                                                               | Deployment, `AuthHook` allowlist content                                      |

Test: if a type name only makes sense to a kinhive user ("Space", "share", "invite"), it is app policy or needs a neutral name before it moves.

### B.3 Licensing

Today `LICENSE` is AGPL-3.0-only, as are `package.json`, `packages/web/package.json` and `packages/backend/Cargo.toml:5`. A library under AGPL makes every program that links it and is offered over a network AGPL as well. That is the point for the app; for a protocol crate that others should embed, it rules out most adopters (proprietary apps, and permissive-licensed open-source projects that do not want to change licence). The upstream crates we build on are permissive: `irpc` is `Apache-2.0/MIT` (crates.io), and so is the iroh family.

| Option                                                                       | Practical consequence                                                                                                                                           | Cheap first step                                                                        | Irreversible part                                                                                     |
| ---------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| L1 Keep AGPL everywhere                                                      | Protocol crate usable by AGPL projects only; an upstream contribution path (R5 § 6.15) gets harder, since iroh projects are MIT/Apache                          | Nothing                                                                                 | Nothing; can relax later                                                                              |
| **L2 Permissive (MIT OR Apache-2.0) for `kinhive-protocol`, app stays AGPL** | Anyone can embed the protocol; the product (UI, policy, services) stays copyleft. Matches the ecosystem. A competitor can build a closed client of the protocol | Set `license` in the new crate's `Cargo.toml` and add its own licence files at creation | Code released under MIT/Apache cannot be pulled back; later versions can change, released ones cannot |
| L3 Dual: AGPL or a commercial licence                                        | Adoption only by those who pay or accept AGPL; needs a contributor licence agreement for outside contributions and someone to sell licences                     | A CLA bot before the first outside contribution                                         | Accepted contributions without a CLA cannot be relicensed                                             |
| L4 AGPL, accept a smaller audience                                           | Same as L1, stated as a choice; publication still possible                                                                                                      | A README line                                                                           | Nothing                                                                                               |
| L5 Extract internally, publish nothing                                       | All engineering benefit of the boundary, none of the reuse; the licence question is deferred                                                                    | Keep `publish = false` in the crate                                                     | Nothing                                                                                               |

**Decision (owner decision 1, answered 2026-11-11): L2 immediately, with L5's `publish = false`.** The crate's manifest carries `license = "MIT OR Apache-2.0"` with `LICENSE-MIT` and `LICENSE-APACHE` committed beside it from creation; `kinhive-backend`, both `package.json` files and the root `LICENSE` stay `AGPL-3.0-only`. Nothing is published before the § B.4 gate.

Why L2 rather than the L5-first path: the repo's public flip is imminent, and the first outside contribution accepted into an AGPL-licensed crate is a one-way ratchet — relicensing to MIT/Apache afterwards needs that code rewritten or every contributor's sign-off. Starting permissive keeps the option to tighten later versions, costs nothing engineering-wise (`publish = false`, version `0.0.0`, no API stability promise), and matches the ecosystem the crate builds on. The app keeps its copyleft leverage, which is where that leverage actually matters.

Why not L2 immediately: R5 already says no publication before a second consumer; deciding the licence of an unpublished crate early buys nothing, while code copied into it from the AGPL app in the meantime is the owner's own and can still be relicensed by him.

_(Superseded by the decision above: the "buys nothing" reading was wrong once the public flip entered the picture, because the ratchet is triggered by an accepted contribution, not by publication.)_

### B.4 Publication and stability policy

Reconciles R5 § 6.5.1 ("no publication or promotion before a second real consumer exists and no stability promises before then") with "open source and reusable":

1. **Source is public with the repo.** Open source means readable and forkable; that happens at the repo's public flip, under the crate's own `MIT OR Apache-2.0` and the app's `AGPL-3.0-only`, with no extra commitment.
2. **crates.io publication** waits for a second real consumer (a project other than kinhive that builds against it). Owner decision 1 is answered — the licence is set at creation — so the consumer is the only gate left. Until then `publish = false`.
3. **Version contract before publication:** `0.x`, breaking changes allowed per minor, changelog required. The **wire** format is versioned separately from the crate: the ALPN name carries the wire major, and every token, head and page carries its own version (R5 § 6.5.1). Iteration happens on the pre-release ALPN `/kinhive/space/0`; the frozen `/kinhive/space/1` is cut only at the freeze point in item 4, with a clean 0-indexed request enum.
4. **A wire commitment is a different promise from a crate 1.0.** irpc 1.0 commits to wire compatibility for its framing (the marker byte is designed so older peers still decode, `rpc.rs` § "Channel messages"). For kinhive, the wire commitment starts the day two independently upgraded installations talk to each other in production — which happens before any crates.io publication. So: wire v1 is frozen at the first release that leaves the owner's own hosts; FRAME-1 is what lets it grow afterwards. The crate API stays unstable until publication.
5. **Spec first.** The standalone wire spec (R5 § 7.6) is published with the source and is the artefact others can implement against, with or without the crate.

### B.5 Compile time and ownership evidence

Measured in this run without building (the card forbids cargo builds): workspace members (1), resolved packages in `Cargo.lock` (538), crate targets (49), source lines per module (§ B.0). Not measured: any compile time.

| Number                                                                      | Status         | Recipe                                                                                                                                                                                                                          |
| --------------------------------------------------------------------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Incremental rebuild of `kinhive-backend` after a one-line edit in `domain/` | `not verified` | Warm target, light env from the project notes: `touch packages/backend/src/domain/space.rs && nice -n 19 cargo build -p kinhive-backend --timings`; read `target/cargo-timings/cargo-timing.html`, repeat 3×, report the median |
| Share of build time in iroh-docs/gossip vs app                              | `not verified` | Same `--timings` report, unit list sorted by duration                                                                                                                                                                           |
| Extra cost of `irpc 1` next to `0.17`                                       | `not verified` | During the § A.2.6 spike: `cargo tree -d -i irpc`, then `--timings` before/after                                                                                                                                                |
| Module dependency graph                                                     | partial        | grep counts in § B.1; full graph with `cargo modules dependencies --lib` (tool not installed) or a `use crate::` parser                                                                                                         |

Ownership: one owner, agent workers serialised by the tracker rule "one build card at a time". Ownership gives no reason to split.

### B.6 Sequenced recommendation

| Rung | Extraction                                                                                                                        | Gate before the next rung                                                     | Cheap first step                     | Falsified if                                                                                                              |
| ---- | --------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| 0    | Measure (§ B.5 recipes)                                                                                                           | Numbers recorded in this analysis                                             | One `--timings` run on a warm target | —                                                                                                                         |
| 1    | In-app: `SpaceId` newtype; break `domain` → `handlers`/`api_types`                                                                | `cargo check` with `domain` free of HTTP imports; no `iroh_docs` in `domain/` | The newtype (§ A.4 step 1)           | The cycle cannot be broken without moving API types into `domain` — then the protocol ids start in a fresh module instead |
| 2    | `kinhive-protocol` crate with ids and the wire-spec stub; `publish = false`                                                       | R5 Phase 1 done; Story 70 harness exists                                      | Empty crate + one type               | The crate needs `rusqlite`/`axum` types to compile → the boundary is in the wrong place                                   |
| 3    | Capability verifier, Space ALPN on irpc, blob gate moved in (R5 Phase 2; the ALPN is fail-closed, only the blob gate is shadowed) | Shadow gate agrees with current gates (R5 G2)                                 | § A.2.6 spike                        | § A.2.6 falsification trigger                                                                                             |
| 4    | Manifest log + key service (R5 Phase 3)                                                                                           | Story 70 parity (R5 G3)                                                       | v2 Spaces behind a flag              | R5 trigger 1                                                                                                              |
| 5    | Reconsider `reconciler` as a crate                                                                                                | Its input is snapshot diffs and the compile-time numbers justify it           | —                                    | No measured compile benefit → stays a module                                                                              |
| 6    | Publication (owner decisions 1 and 3)                                                                                             | Second real consumer exists; wire spec reviewed                               | `publish = false` → `true`           | No consumer appears → stays unpublished, which costs nothing                                                              |

---

## Owner decisions

All six answered by the owner (baterja) on 2026-11-11. The picks are final and the Canvas writes them in; the recommendation text below is kept as the record of what was weighed.

1. **Licence for the reusable protocol crate.** Blocks rung 6 and any public promotion. Options: L1 AGPL everywhere; L2 MIT OR Apache-2.0 for the protocol crate only; L3 dual licence; L4 AGPL with a smaller audience; L5 extract, publish nothing. ~~Recommended: L5 now, prepared for L2~~ **Decided: L2 immediately, combined with L5's `publish = false`** — `packages/protocol` carries `license = "MIT OR Apache-2.0"` with its own `LICENSE-MIT` and `LICENSE-APACHE` from creation, `kinhive-backend` and both `package.json` files stay `AGPL-3.0-only`, and nothing is published until a second real consumer exists. The reason for moving off L5: the repo's public flip is imminent, and accepting even one outside contribution into an AGPL-licensed crate creates a ratchet that cannot be undone without a rewrite or contributor sign-off, whereas permissive-now can still be tightened for later versions. Permissive code links into an AGPL binary without friction; the reverse is not true.
2. **RPC framing for the Space ALPN.** Blocks § A.4 step 4. Options: a) `irpc 1.x` with FRAME-1 and capability-in-first-request; b) hand-rolled postcard framing with a fixed capability header. **Decided: a)**, gated by the one-day spike and the falsification trigger in § A.2.6, with three hardening rules that ship as part of the decision, written against what `irpc 1.0` actually offers: bounded wrapper types on every field of the outer request enum, which cap amplification _inside_ a frame (the frame allocation itself is `MAX_MESSAGE_SIZE` and not settable, so a concurrency semaphore in a hand-written `read_request_raw` loop is what bounds it); a per-connection strike counter for malformed and oversize frames and rejected capabilities, with decode failures on a separate, much larger budget so FRAME-1's unknown-discriminant tolerance survives; and a single capability-envelope dispatcher so a future append-only variant cannot omit the gate.
3. **When the wire format is frozen.** Options: a) at the first release that leaves the owner's own hosts; b) at crates.io publication. **Decided: a)**, because two independently upgraded installations already depend on it then. Iteration happens on `/kinhive/space/0`; `/kinhive/space/1` is cut at the freeze with a clean 0-indexed enum, because under FRAME-1 `postcard` discriminants are positional and a retired variant becomes a permanent tombstone.
4. **Crate name.** Options: a) `kinhive-protocol`; b) a neutral name (no product prefix) chosen at publication; c) R5's `kinhive-protocol`. **Decided: a) now, b) at publication**, placed at `packages/protocol` to match `packages/backend` and `packages/web` — renaming an unpublished workspace crate is a find-and-replace.
5. **Hand-rolled ALPNs.** Options: a) keep them unchanged and delete them when their function moves to the Space ALPN; b) port them to irpc first. **Decided: a)** (§ A.3).
6. **Catalog (Story 98, #212) placement.** Options: a) a request on the Space ALPN, held until § A.4 step 4; b) its own ALPN now. **Decided: a)**, because b) adds an ALPN to retire and a scan fingerprint (R5 T2).

## Growth laws

| Artefact introduced here                            | Growth law                            | Pruning rule                                                                           | Cheap forced growth by one actor?                               |
| --------------------------------------------------- | ------------------------------------- | -------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| Request variants in the Space enum (FRAME-1)        | Append-only, one per protocol feature | Retired variants stay as reserved tags forever (removing them shifts postcard tags)    | No: only the protocol authors add variants                      |
| Concurrent ALPNs                                    | +1 Space ALPN at step 4; −3 by step 8 | Each legacy ALPN deleted at the step named in § A.4                                    | No                                                              |
| Duplicate `irpc` versions                           | 2 while iroh-blobs is on `^0.17`      | Removed by an iroh-blobs release on `irpc ^1`                                          | No                                                              |
| Undecodable requests kept on a connection (FRAME-1) | Per connection, per request           | App-level misbehaviour counter closes the connection; per-connection concurrency limit | Yes without the counter — the counter is part of FRAME-1's cost |

## Not verified

- Every compile-time number (§ B.5).
- The irpc decode cost at the request size cap, and whether every Space request fits "capability in the first request" (the § A.2.6 spike).
- The full intra-crate module graph; the grep counts undercount grouped imports.
- Whether n0's wire-compatibility commitment for irpc 1.x is written down beyond the 1.0 post and the marker-byte design in the module docs.
- #305's verification state (the code change is on `main`, the issue is open).

## Evidence index

| Fact                                                          | Evidence                                                                                                                                                                                         |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Workspace, crate, licence                                     | `Cargo.toml:1-4`; `packages/backend/Cargo.toml:1-5`; `LICENSE`; both `package.json`                                                                                                              |
| Pins                                                          | `Cargo.lock`: iroh 1.4.1, iroh-blobs 0.103.1, iroh-docs 0.101.0, iroh-gossip 0.101.0, irpc 0.17.0                                                                                                |
| `IROH_ALPNS`, `AuthHook`                                      | `src/auth.rs:37-83`                                                                                                                                                                              |
| Gossip wiring                                                 | `src/startup.rs:19-20,184-187,241`                                                                                                                                                               |
| Own ALPNs                                                     | `src/protocol/entitlement_claim.rs:49,56,390-457`; `src/protocol/reshare_write.rs:32,35,210-261`                                                                                                 |
| `Space.id`                                                    | `src/domain/space.rs:24`                                                                                                                                                                         |
| `space_authors`                                               | `src/store/mirror_state/migrations.rs:44`; `src/store/mirror_state/mod.rs:611-624`                                                                                                               |
| Announce retirement                                           | commit `3bee0fb`; #305 OPEN                                                                                                                                                                      |
| irpc 1.0.0 facts                                              | crate source `irpc-1.0.0`: `src/rpc.rs:1-148,149,458-481,1597-1704,1783`; `src/channel.rs:33-90`; `src/lib.rs:433,689-874`; `src/rpc/iroh_impl.rs:143-157`; `irpc-derive-1.0.0/src/lib.rs:30-58` |
| irpc versions and licence; irpc-schema; upstream `irpc ^0.17` | crates.io API, queried 2026-11-10                                                                                                                                                                |
