# REASONS Canvas — Story #374 rung 3a: plane-correct protocol foundation

| Field      | Value                                                                                                                                                                                       |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Canvas ID  | GH-374-202612010132-[Canvas]-rung-3a-foundation                                                                                                                                             |
| Story      | #374                                                                                                                                                                                        |
| Status     | Draft — for owner review                                                                                                                                                                    |
| Analysis   | `spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md` (owner answers § 9); `spdd/analysis/GH-374-20261130-[Analysis]-discover-and-frozen.md` (§ 7, Discover withdrawn) |
| Norms      | `spdd/template/backend-norms.md`                                                                                                                                                            |
| Safeguards | `spdd/template/global-safeguards.md`                                                                                                                                                        |

This Canvas supersedes the rung-3a half of § "Rung 3 — Space ALPN" in `spdd/prompt/GH-374-202611111117-[Feat]-protocol-crate-and-space-alpn.md` (`:248-311`). Its Task 5 capability shape (`:252-258`) no longer applies. Its Tasks 6 and 7 survive only in the parts this Canvas restates; everything else in them moves to rung 3b (see O).

**Path convention.** Every `file:line` citation was checked on this worktree at `17eabc33` (merge of #609). Short labels:

- **A27** = `spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md`
- **A30** = `spdd/analysis/GH-374-20261130-[Analysis]-discover-and-frozen.md`
- **R8** = `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`
- **FZ** = `spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md`
- **MS** = `spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md`
- **OLD** = `spdd/prompt/GH-374-202611111117-[Feat]-protocol-crate-and-space-alpn.md`

Citations of upstream crate source name the version resolved by `Cargo.lock` (`irpc 1.0.0` at `Cargo.lock:2333-2334`, `iroh-base 1.5.0` at `Cargo.lock:2026-2027`) and a path inside that crate. They are not paths in this repository.

---

## R — Requirement

Rung 3a is the **library-only, plane-correct foundation** of the Space protocol in `kinhive-protocol`. It is complete when the crate has:

1. **Rewritten wire text.** `packages/protocol/WIRE.md` becomes the normative pre-release contract. It separates the control plane from the byte plane and limits "the hash is the capability" to the byte plane. It limits the proof-in-first-request rule to control-plane streams and records the two artefacts, the rights vocabulary, the error-code range and the admission rule.
2. **Bounded deserializers.** Length-capped byte and sequence wrappers reject an oversize length prefix before they allocate. This hardening sits inside a frame, below `irpc`'s 16 MiB frame cap.
3. **The FRAME-1 / ALPN / error-code skeleton.** The `/kinhive/space/0` identifier, append-only error codes from `16`, a strike budget for malformed frames, oversize frames, timeouts and refusals, and a separate, larger decode-failure budget.
4. **Two pure artefacts with verifiers.** The **owned capability window** is signed by a device certified up to `K`, is finite, bound to a holder and carries Fetch, Read and Write. The **frozen receipt** is signed by `K`, has no term, is bound to `(K, R)` and carries Fetch, plus Read when key material was released. Both are control-plane objects with pure, offline verifiers that take their state (clock, deny inputs, expected publication) as arguments.
5. **The accept loop.** It is generic over the request type, holds one shared fair semaphore of frame permits, and wraps every permit-holding read in a deadline that does not depend on `active_handlers`. A timeout releases the permit, ends the stream and counts a strike. Every request passes one authorization funnel before its handler runs, and the permit is released before a long-lived handler is spawned.
6. **Loopback tests.** Real `iroh` endpoints on the local host exercise framing, both misuse budgets, the deadline rule, starvation and the authorization funnel, without a production router mount.

There is no production router mount, no change under `packages/backend/`, no change to `specs/`, and no concrete control-plane request variant.

---

## E — Existing Context

### The crate today

- `kinhive-protocol` is a workspace member (`Cargo.toml:2-5`). Its manifest declares `hex`, `iroh` (default features off), `irpc 1`, `postcard` and `serde`, and no `tokio` (`packages/protocol/Cargo.toml:8-13`). `irpc` is declared but nothing in `packages/protocol/src/` uses it (negative `git grep` for `irpc`, `tokio` and `read_request` in that directory, run on this worktree).
- The code is identity-only. `lib.rs` declares `pub mod id` and re-exports `SpaceCapability`, `SpaceId` and `SpaceIdParseError` (`packages/protocol/src/lib.rs:8-10`). `SpaceId` is a 32-byte newtype (`packages/protocol/src/id.rs:13-14`).
- `SpaceCapability` is `Read | Write` (`packages/protocol/src/id.rs:80-85`). It is the iroh-docs namespace capability the backend converts from `iroh_docs::CapabilityKind` (`packages/backend/src/doc_keys.rs:59-65`), re-exports (`packages/backend/src/domain/space.rs:15`, `packages/backend/src/lib.rs:47`) and maps onto share API types (`packages/backend/src/api_types.rs:229-230`). It is not the window rights vocabulary, and rung 3a leaves it untouched.
- `packages/protocol/tests/` does not exist yet (negative `ls` on this worktree).

### `WIRE.md` is a contradictory stub

- It is headed as a stub "completed normatively in Rung 3 Task 8" (`packages/protocol/WIRE.md:1-3`).
- The CORE bullet calls the byte-plane rule "the hash-is-capability fetch test" (`packages/protocol/WIRE.md:9`). The FRAME-1 bullet says "Every stream carries its authorization proof in its first request message" (`packages/protocol/WIRE.md:26`). Read as rules over every stream, the two contradict each other. Read as scoped to different planes, they do not (A27 § 2.1, `:82-86`).
- The ALPN identifiers `/kinhive/space/0` and `/kinhive/space/1` are recorded (`packages/protocol/WIRE.md:17-18`), as are `irpc` framing, append-only discriminants, decode-failure tolerance and error codes from `16` (`packages/protocol/WIRE.md:22-27`).

### Nothing is mounted

- The backend router accepts blobs, gossip, docs, `entitlement_claim` and `reshare_write`, then spawns. There is no Space ALPN (`packages/backend/src/startup.rs:236-258`).
- `AuthHook` manages only the docs, blobs and gossip ALPNs (`packages/backend/src/auth.rs:42`) and defaults to `AuthMode::Open` (`packages/backend/src/auth.rs:73-75`).

### The byte plane still uses the projected-grant gate

- `authorize_blob_access` allows a fetch when the requester holds a projected grant for a share that references the hash (`packages/backend/src/blob_auth.rs:356-388`). The living spec states this as AUTH-006 to AUTH-010, AUTH-020 and AUTH-021 under § "Blob-Level Authorization" (`specs/authorization.md:49-63`).
- `specs/authorization.md` goes from § "Defence-in-Depth Layers" straight to § "Directional Trust Model" with no Space control-plane section between them (`specs/authorization.md:306-318`). `AUTH-043` is the highest ID defined there, and `AUTH-044` appears nowhere under `specs/`, `packages/` or `scripts/` (negative `git grep` on this worktree).

### `irpc 1.0.0` facts the loop has to live with

- `MAX_MESSAGE_SIZE` is a 16 MiB constant (`irpc-1.0.0/src/rpc.rs:149`; MS `:101`).
- `read_request_raw` (`irpc-1.0.0/src/rpc.rs:1798-1804`) waits for the next bidirectional stream (`connection.accept_bi()`, `irpc-1.0.0/src/rpc.rs:1821`) and allocates the frame body (`vec![0; size as usize]`, `irpc-1.0.0/src/rpc.rs:1911`) in one opaque call. A caller cannot hold a permit around only the body read.
- `IncomingRemoteConnection` is sealed (`irpc-1.0.0/src/rpc.rs:1741`, `irpc-1.0.0/src/lib.rs:361-362`), so a caller cannot accept the stream itself and hand it to `irpc`.
- When `irpc` itself fails a frame (oversize, malformed, decode failure), it stops the receive side and resets the send side with that error's code (`irpc-1.0.0/src/rpc.rs:1849-1852`). A stream that is dropped instead of reset _finishes_, which a client reads as the end of the response (comment at `irpc-1.0.0/src/rpc.rs:1841-1842`).
- The owner kept `irpc` with no fork and no hand-written frame reader (A27 § 9, `:234-240`). A27 § 10 holds the unfiled upstream request for a phase-exposed reader (`:248-262`).

### Signature primitives already in the dependency tree

`iroh` 1.5 re-exports `PublicKey`, `SecretKey`, `Signature` and `SignatureError` from `iroh-base` (`iroh-1.5.0/src/lib.rs:285-288`). `PublicKey::verify` and `SecretKey::sign` exist (`iroh-base-1.5.0/src/key.rs:134`, `:323`), and `Signature` wraps an `ed25519_dalek::Signature` (`iroh-base-1.5.0/src/key.rs:376`). R8's token is Ed25519-signed (R8 `:966`). Rung 3a needs no new signature dependency.

### The spike has already run

OLD Task 0 (`OLD:193-198`) ran outside the repository. Its results and a review of them are on #374: the falsification trigger did not fire. The review names two test gaps that rung 3a must close. The spike never pushed the decode-failure budget past its limit, and it hit the strike budget only through rejected capabilities, never through malformed or oversize frames. The same review ties permit sizing to #391's per-configuration memory budgets.

### Tooling prerequisites (landed, not tasks here)

- `check-invariants.mjs` treats `packages/protocol/tests/` as test files and binds citations to test functions (`scripts/check-invariants.mjs:224`; #607). A file-header citation expands to every test in its file (#609).
- `spec-owner.mjs` gates `packages/protocol/{src,tests}` (`scripts/spec-owner.mjs:26-35`; #607).
- `check-spec-links.sh` requires a `Spec:` line in every `packages/protocol/tests/*.rs` except `support.rs` (`scripts/check-spec-links.sh:57-75`). It resolves only `specs/<file>.md § "<heading>"` references (`scripts/check-spec-links.sh:114-129`). `check-invariants.mjs` binds only citations that name at least one statement ID (`scripts/check-invariants.mjs:362`).
- A commit that touches `packages/protocol/src/` or `packages/protocol/tests/` triggers the SPDD gate (`scripts/hooks/commitmsg-spdd-instruction-gate.sh:38`).
- `pnpm test:backend` already runs `cargo nextest run --workspace` (`package.json:40-42`).

---

## A — Approach

### A.1 Two planes

**Decision.** The Space protocol has two planes, and the words "capability" and "proof" belong to only one of them.

- **Control plane** — the `/kinhive/space/0` ALPN. Its operations release keys, refresh authority, submit writes, admit a holder to coverage metadata, or expose heads and catalog metadata (A27 § 2.1, `:84`). Every control stream carries a proof in its first request message, and the proof is verified before any handler body runs or any response byte leaves.
- **Byte plane** — `iroh-blobs`. It moves hash-addressed ciphertext: content blobs and encrypted manifest pages. **The byte plane carries no capability.** "The hash is the capability" applies to this plane only. A fetch is served unless the serving node's own per-request decision refuses it. For an owned Space that decision checks the deny list in the newest head the node holds. For a frozen Space there is no deny list, so the decision is local policy alone (A27 § 2.2, `:90-96`; R8 `:3289`; FZ `:183-185`).

**Reason.** Under R6 a peer cannot derive a Space ciphertext hash without membership material, and the provider learns only that someone asked for a hash (A27 `:94`, `:104`). A capability on the byte plane would put Space, rights, holder and freshness metadata on the hot path. It would make every store node depend on control-plane state. It would also give a frozen Space the post-publication verifier role its design removes (A27 § 2.3, `:98-105`). The idea layer points the same way: anyone who holds content may offer it onward, and whether they do is their own choice rather than a second permission (`idea/protocol.md:12`). Pulling is an access level of its own, separate from reading (`idea/read.md:15`).

**Rejected alternative.** One universal capability envelope over both planes, plus a session cache that carries a control-plane capability over to the blob ALPN (OLD Task 6 step 4 and Task 7, `OLD:269`, `:306-311`). This is the plane merge A27 § 2.3 rejects. Control-plane dispatch still has exactly one authorization funnel, but the funnel never runs on `iroh-blobs` streams (A27 § 5, `:197`).

**Consequence for rung 3a.** No code in this rung touches the byte plane. `WIRE.md` states the byte-plane rule as the target contract and names today's projected-grant gate as the behaviour still enforced until rung 3b's shadow work and cutover.

### A.2 Two artefacts, not one capability type

**Decision.** The owned capability window and the frozen receipt are two types, with separate domain-separation tags, signers, field sets and verifiers. Neither is a variant of the other.

| Question        | Owned capability window                                                                         | Frozen receipt                                                                   |
| --------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Signer          | an owner device whose certificate is signed by `K` (R8 `:3216-3217`)                            | `K` itself, no device and no chain (FZ `:132`, `:85`)                            |
| Rights          | Fetch, Read, Write; Read implies Fetch; Write only together with Read (A27 § 9, `:242`)         | Fetch always; Read only when key material was released (FZ `:129`)               |
| Lifetime        | finite `[not_before, expiry]`, never longer than the twelve-month protocol maximum (R8 `:1715`) | no time field of any kind (FZ `:134`)                                            |
| Line            | line id, cycle, optional predecessor link (R8 `:474`, `:1712`)                                  | none                                                                             |
| Holder check    | holder must equal the TLS-authenticated peer (R8 `:973`)                                        | names a holder for consent and coverage; not checked by the verifier (FZ `:136`) |
| Verifier inputs | `now`, clock-skew allowance, deny inputs (line id, capability id, issuing device)               | expected `(K, R)` only (FZ `:136`)                                               |
| Plane           | control plane only                                                                              | holder-set control plane only (FZ `:142`)                                        |

**Reason.** A frozen receipt "is not an entitlement … so it lands as a different object kind, not as an entitlement with `expiry = null`" (FZ `:148`). A single type with an optional expiry imports the owned lifecycle into the frozen kind. Merging signers would also make a device-signed object verifiable where only a `K`-signed one is legitimate.

**Rejected alternatives.**

- The closed PR's `Capability { space, kind, … }` with optional expiry, together with `Verified` and `StoreCapabilityVerifier` (A27 § 5, `:196`). It fits neither artefact.
- OLD Task 5's async `CapabilityVerifier` and `MintPolicy` traits (`OLD:256-257`). `Mint` is removed (R8 `:3242-3250`). An async verifier wrapping store lookups is the store-backed universal verifier that A27 § 1.2 keeps out of rung 3a (`:44`). The pure verifiers here take a deny-input snapshot and the clock as arguments. Rung 3b loads the snapshot asynchronously and calls the pure check.

**Domain separation.** Each signed object signs `tag || postcard(body without signature)`, with a tag unique to its kind. The device certificate's tag is `owner-device/v1` (R8 `:3142`). The window and the receipt get their own tags, recorded in `WIRE.md`. A signature made for one kind therefore never verifies as another.

**Layout complete at birth.** `postcard` encodes struct fields by position, so a signed artefact cannot gain a field later without a new version. The window therefore carries the whole field set A27 § 3.1 and R8 list from the first release (A27 `:125-127`). That includes the line id, cycle, predecessor link and the extension marker with its expired cycle and holder-signed nonce (R8 `:1721`). Rung 3a checks them structurally. The operations that issue renewals and extensions are rung 3b.

### A.3 Rights vocabulary

**Decision.** The owned window's rights field is a validated set over `{Fetch, Read, Write}`. The only valid combinations are `{Fetch}`, `{Fetch, Read}` and `{Fetch, Read, Write}`, and decoding rejects any other bit pattern. The implication is explicit on the wire rather than inferred, so a verifier never guesses. A path scope is present if and only if Write is present, because Read carries no path scope since R8 (R8 `:492`; A27 `:125`). The receipt's rights field accepts only `{Fetch}` and `{Fetch, Read}`, and receipt issuing and verification both reject anything else (A27 § 9, `:242`).

The idea layer is the source of the Write rule: whoever may change a Space can also see it (`idea/write.md:12`), and a frozen Space never changes at all (`idea/write.md:7`).

- **Discover is not a right** and has no bit. Catalog visibility is the serving node's policy, and an owned Space is listed only by the owner's own nodes (A30 § 7, `:84-100`).
- **Store is not a window right.** It is a provider-minted contract over the provider's own disk (A30 `:96`).

**Rejected alternative.** An ordered level (Fetch < Read < ReadWrite). It also makes invalid states unrepresentable, but the parked product question in A30 § 7 (`:100`) could bring back a narrow owner-signed credential, and that would not sit on a ladder. A validated set leaves room to append a bit later.

**Refused at dispatch.** A right that no implemented operation consumes is refused when a request tries to use it, never silently accepted (A27 § 9, `:242`). In rung 3a the funnel maps each operation to the one right it requires. If an operation has no implementation, the mapping returns "none", and "none" is a refusal with its own error code, never "no right needed". Verified rights are never stored as session authority beyond the single request they admitted.

### A.4 The accept loop under the owner's Q1 answer

**Decision (encoded from A27 § 9, `:238-240`).** A frame permit may be held across a wait the peer controls only under a deadline that does not depend on `active_handlers`. A timeout releases the permit, ends the stream and counts a strike. The permit covers the read, the decode and the authorization decision, and it is released before any long-lived handler is spawned. Memory exposure stays `permits × 16 MiB`, and the permit count is sized against that product. A fair semaphore queue keeps a legitimate peer from waiting behind every quiet connection.

```mermaid
flowchart TD
  A["acquire shared permit (fair queue)"] --> B["read_request_raw under read deadline"]
  B -->|deadline elapsed| T["drop read future, release permit, strike"]
  B -->|oversize or malformed| S["strike (irpc already reset the stream)"]
  B -->|decode failed| D["decode-failure budget"]
  B -->|connection closed| X["leave loop"]
  B -->|request decoded| F["authorization funnel (permit still held)"]
  F -->|refused| R["reset stream with code 16 or above, strike, release permit"]
  F -->|admitted| H["release permit, then spawn handler"]
  T --> C{"budget exhausted?"}
  S --> C
  D --> C
  R --> C
  C -->|yes| Z["close connection with code 16 or above"]
  C -->|no| A
  H --> A
```

- **Fairness.** `tokio::sync::Semaphore` hands out permits in FIFO order. The permit pool is one `Arc<Semaphore>` shared by every connection the handler serves. A per-connection pool would bound nothing, because `ProtocolHandler::accept` runs one loop per connection (OLD `:267`).
- **One deadline, no branch on `active_handlers`.** The loop has no code path that waits without a deadline. A27 § 4 traced the closed PR's defect to exactly such a branch: it waited unbounded whenever at least one handler was active (`:161`).
- **Authorization is bounded work.** In rung 3a the funnel is synchronous and pure. When rung 3b adds asynchronous lookups, they must run inside the same deadline.
- **Strikes.** Oversize frames, malformed frames, timeouts and funnel refusals count against the strike budget. `DecodeFailed` counts against its own, larger budget so that FRAME-1's tolerance for unknown discriminants survives (A27 `:176`; MS `:326`). When either budget is exhausted, the connection closes with its own code of `16` or above. Budget sizes, the read deadline and the permit count are constructor parameters. The record fixes none of them, so rung 3a fixes none (see Open questions).

**Rejected alternatives.**

- A phase-exposed fork, or a hand-written frame reader. The owner declined both (A27 § 9, `:234`).
- Holding the permit with no deadline whenever handlers are active. That was the closed PR's loop and the starvation vector (A27 § 4, `:161`).

### A.5 Generic over the request type

**Decision.** The loop and the funnel are generic over an `irpc` `Service` type. Every request exposes its proof and its operation through a small trait. Rung 3a defines **no production request enum**, and the loopback tests define a test-only service.

**Reason.** Request discriminants are positional and append-only on a given ALPN (`packages/protocol/WIRE.md:24`). A27 § 1.2 says rung 3a must not burn discriminants on concrete control operations (`:44`).

**Rejected alternative.** OLD Task 6's `SpaceRequest { Mint(MintRequest) }` (`OLD:264`). `Mint` is removed, and that variant would occupy discriminant 0 forever.

**The proof type.** The proof each request carries first is an append-only enum: owned window, frozen receipt. In rung 3a the funnel admits only owned windows. A frozen receipt is verified by its pure verifier, but the funnel has no operation that consumes it, so it is refused under A.3's rule. Receipt admission to the coverage exchange is rung 3b (A27 § 1.3, `:53`).

---

## S — Steps / Tasks

Each task is one commit-sized file group. Every commit carries `SPDD: full`, `Story: #374` and `Instructions-Read:` and includes this Canvas or a reference to it (see N). Tasks 2–6 each add their own unit tests. Task 7 adds the loopback suite.

### Task 1 — Rewrite `WIRE.md`

- **Files:** `packages/protocol/WIRE.md`; the module doc in `packages/protocol/src/lib.rs:1-4` if its wording changes.
- **Shape:** remove the stub header (`:1-3`). Sections, in order:
  1. **Status.** Pre-release on `/kinhive/space/0`. Normative for what the crate implements. Request variants are reserved for rung 3b.
  2. **Planes.** The A.1 text, including the plain sentence that the byte plane carries no capability. State that "hash is the capability" applies to the byte plane only and that control streams carry the proof rule. Name today's projected-grant gate (`specs/authorization.md` § "Blob-Level Authorization") as still in force until rung 3b.
  3. **Profiles.** Keep CORE, OWNED and FROZEN (`:7-13`). Reword the CORE bullet so that the fetch test is byte-plane only.
  4. **ALPN.** Unchanged (`:17-18`).
  5. **Framing (FRAME-1).** State the frame layout normatively enough that a non-`irpc` peer can implement it from the text (MS `:156`): a varint length prefix, a `postcard` body, one QUIC bidirectional stream pair per request, the 16 MiB ceiling, append-only discriminants and the decode-failure tolerance. Scope the proof rule to control-plane streams.
  6. **Admission.** The A.4 rule in protocol terms: shared permits, the deadline independent of active handlers, timeout → release, end and strike, the exposure of `permits × 16 MiB`, and the two budgets.
  7. **Error codes.** An append-only table from `16` covering proof refused, operation not implemented, strike budget exhausted, decode budget exhausted and read deadline elapsed. Values are assigned in table order and never reused.
  8. **Artefacts.** The device certificate (R8 `:3142` field list), the owned window and the frozen receipt: field lists, domain tags, the signed-bytes rule, valid rights sets and verification checklists. Add the sentence that neither artefact is ever presented on the byte plane.
  9. **Rights.** Fetch, Read and Write as owner-minted rights. Store is provider-local and not a window right. Discover is not a right, and catalog visibility is serving-node policy.
  10. **Bounds.** The maximum length of every variable-length field, as named constants matching the code.
- **Completion:** no sentence applies the proof rule to every stream. No sentence puts a capability on a byte-plane fetch. Every constant and tag in the text matches a constant in the code, as checked in review against Tasks 2–5.

### Task 2 — Bounded deserializers

- **Files:** `packages/protocol/src/bounded.rs`; `packages/protocol/src/lib.rs` (module declaration).
- **Shape:** `BoundedBytes<const MAX: usize>` and `BoundedVec<T, const MAX: usize>`, each with a `Deserialize` impl that checks the declared length or `size_hint` against `MAX` _before_ reserving, and keeps checking the element count while it pushes. `Serialize` matches the plain `Vec` encoding, so the wire layout is a normal `postcard` sequence. Construction returns a typed error above `MAX`.
- **Tests (unit, in-module):**
  - `bounded_bytes_rejects_oversize_prefix_before_allocating` — a frame that declares `MAX + 1` bytes but carries fewer fails with the bound error, not end-of-input. A frame that declares a length near `u64::MAX` fails the same way.
  - `bounded_vec_rejects_count_above_max`
  - `bounded_types_round_trip_at_max_and_match_vec_encoding`
- **Completion:** the three tests pass, and no artefact or proof type in Tasks 4–5 holds an unbounded `Vec` or `String`.

### Task 3 — FRAME-1 / ALPN / error-code skeleton

- **Files:** `packages/protocol/src/wire.rs`; `packages/protocol/src/lib.rs`.
- **Shape:**
  - `pub const SPACE_ALPN: &[u8] = b"/kinhive/space/0";`
  - `#[non_exhaustive] pub enum SpaceErrorCode` with explicit values from `16` matching Task 1's table, plus a conversion to `iroh`'s varint error code.
  - `StrikeBudget`: a pure counter with separate limits for strikes and decode failures and a `record(Outcome) -> Verdict` that reports `Continue` or `Close(SpaceErrorCode)`.
  - `Outcome`: classifies each `irpc::rpc::ReadRequestError` arm (`MaxSizeExceeded`, `Malformed`, `DecodeFailed`, connection closed or failed), plus deadline elapsed and funnel refusal.
- **Tests (unit, in-module):**
  - `strike_budget_closes_at_its_limit` — oversize, malformed, timeout and refusal each count.
  - `decode_failures_count_only_against_their_own_budget`
  - `connection_end_is_not_a_strike`
- **Completion:** tests pass. No wire constant appears in the code without its `WIRE.md` entry.

### Task 4 — Owned window, device certificate and verifier

- **Files:** `packages/protocol/src/rights.rs`, `packages/protocol/src/owned.rs`; `packages/protocol/src/lib.rs`.
- **Shape:**
  - `rights.rs`: `Right { Fetch, Read, Write }`; `WindowRights` and `ReceiptRights` as validated sets (A.3) with `Deserialize` that rejects invalid patterns.
  - `owned.rs`:
    - `DeviceCertificate`: tag, anchor `SpaceId`, device key, ceremony nonce, proof of possession, signature by `K`.
    - `OwnedWindow`: version, anchor `SpaceId`, the issuing `DeviceCertificate`, holder `EndpointId`, `WindowRights`, optional write path scope as `BoundedVec<BoundedBytes<_>, _>`, `not_before`, `expiry`, capability id, line id, cycle, optional predecessor id, optional extension (expired cycle, holder-signed nonce), and signature by the device key.
    - `trait DenyView { fn is_denied(&self, entry: DenyKey) -> bool }`, where `DenyKey` is a line id, a capability id or a device key. Revoking a device covers what it signed (R8 `:3216`).
    - `verify_window(&OwnedWindow, peer: &EndpointId, now, skew, &impl DenyView) -> Result<VerifiedWindow, WindowError>`. The checks: the certificate is signed by the anchor `K` with the right tag and a valid proof of possession; the window is signed by the certified device; the holder equals `peer`; `not_before - skew <= now < expiry + skew`; `expiry - not_before` is within the protocol maximum; the line shape holds (no predecessor on the first cycle, a predecessor on every later one, and an extension's expired cycle below the current one, with the nonce signed by the holder); and none of the line id, capability id or device key is denied.
    - `VerifiedWindow` exposes rights and scope only. It cannot be built outside the module.
    - A `sign_window` helper for tests and for rung 3b's issuer refuses invalid rights or a missing write scope.
- **Tests (unit, in-module):**
  - `valid_window_verifies`
  - `window_for_another_peer_is_refused`
  - `window_outside_its_interval_is_refused_with_skew_applied`
  - `window_longer_than_protocol_maximum_is_refused`
  - `certificate_not_signed_by_anchor_is_refused`
  - `certificate_with_bad_proof_of_possession_is_refused`
  - `window_not_signed_by_certified_device_is_refused`
  - `denied_line_capability_or_device_is_refused`
  - `invalid_rights_patterns_do_not_decode` — Write without Read, Read without Fetch, empty set, unknown bit.
  - `scope_present_iff_write`
  - `line_shape_is_checked`
  - `receipt_signature_does_not_verify_as_window` — domain separation.
  - `tampered_field_breaks_signature`
- **Completion:** tests pass. `verify_window` performs no I/O and reads no clock.

### Task 5 — Frozen receipt and verifier

- **Files:** `packages/protocol/src/frozen.rs`; `packages/protocol/src/lib.rs`.
- **Shape:**
  - `FrozenReceipt`: version, `space` (`SpaceId` = `K`), `root` (32 bytes, `R`), holder `EndpointId`, `ReceiptRights`, receipt id, `issued_at`, signature by `K` (FZ `:121-134`). It has no expiry, window, line or chain field.
  - `verify_receipt(&FrozenReceipt, expected_space, expected_root) -> Result<VerifiedReceipt, ReceiptError>` checks the signature under `K` and the `(K, R)` binding, and nothing else (FZ `:136`).
  - `sign_receipt` refuses any rights outside `{Fetch}` or `{Fetch, Read}`.
- **Tests (unit, in-module):**
  - `fetch_and_fetch_read_receipts_verify`
  - `receipt_with_write_is_refused_at_issue_and_at_decode`
  - `receipt_for_other_root_or_space_is_refused`
  - `tampered_receipt_is_refused`
  - `window_signature_does_not_verify_as_receipt`
- **Completion:** tests pass. The verifier signature takes no time or deny input.

### Task 6 — Accept loop and authorization funnel

- **Files:** `packages/protocol/src/accept.rs`; `packages/protocol/Cargo.toml`; `packages/protocol/src/lib.rs`.
- **Shape:**
  - `Cargo.toml` gains `tokio` with the `sync`, `time` and `rt` features (semaphore, timeout, spawn) and `tracing` for strike logs. Feature lists stay minimal.
  - `trait CarriesProof { fn proof(&self) -> &Proof; fn operation(&self) -> Self::Op; }` and `enum Proof { Owned(OwnedWindow), Frozen(FrozenReceipt) }` (append-only).
  - `trait Dispatch<S>: Send + Sync + 'static { fn required_right(&self, op) -> Option<Right>; fn deny_view(&self) -> …; fn now(&self) -> …; fn spawn(&self, admitted: Admitted<S>, rx, tx); }`. `required_right` returning `None` is a refusal (A.3).
  - `struct AcceptConfig { permits: Arc<Semaphore>, read_deadline: Duration, skew: Duration, strike_limit: u32, decode_limit: u32 }`, with no `Default` impl, because the record fixes none of these values.
  - `struct SpaceAcceptLoop<S, D>` implementing `iroh::protocol::ProtocolHandler`. Each iteration does what A.4's diagram shows. On a funnel refusal the loop resets `tx` with the code before the permit drops and before any handler code runs. On admission the permit drops, then `spawn` runs.
  - The loop records the tracing regression of `read_request_raw` against `Handler` (OLD `:266`) as a code comment.
- **Tests:** in Task 7 (loopback only; the loop has no meaningful unit seam).
- **Completion:** `cargo clippy --workspace --tests -- -D warnings` is clean. There is no `.await` on a peer-controlled future outside `tokio::time::timeout`, and no branch on the number of active handlers, both checked by review against the diagram.

### Task 7 — Loopback tests

- **Files:** `packages/protocol/tests/space_accept_loop.rs`, `packages/protocol/tests/support.rs` (endpoint pair, test service, raw-frame writer); `[dev-dependencies]` in `packages/protocol/Cargo.toml` (`tokio` with `macros` and `rt-multi-thread`; `iroh` features needed to bind, under dev only).
- **Shape:**
  - Two `iroh::Endpoint`s built with `presets::Minimal`, as `packages/backend/tests/auth_hook.rs:56-58` and `:76-78` already do, joined through an `iroh::protocol::Router` that exists only in the test.
  - A test-only `irpc` service with:
    - one `rpc` operation consuming Fetch;
    - one `server_streaming` operation consuming Fetch (the long-lived handler);
    - one operation whose `required_right` is `None` (models "a right no implemented operation consumes").
  - Raw frames for the oversize, malformed and unknown-discriminant cases are written over a bare bidirectional stream.
  - The file header carries the `Spec:` line (see Open question 4).
- **Tests:**
  - `refused_proof_reaches_no_handler_and_sends_no_payload` — the stream is reset with the refusal code and the handler invocation counter stays at zero.
  - `admitted_request_reaches_its_handler`
  - `unimplemented_operation_is_refused_even_with_a_valid_window` — the window carries Write.
  - `frozen_receipt_is_refused_at_dispatch_in_rung_3a`
  - `oversize_and_malformed_frames_close_the_connection_at_the_strike_limit` (spike gap).
  - `decode_failures_are_tolerated_below_their_budget_and_close_above_it` (spike gap).
  - `quiet_connections_delay_a_valid_request_by_at_most_one_deadline` — fill every permit with quiet connections, each with one active streaming handler; a further valid request completes within one read deadline plus a stated scheduling margin, not immediately (A27 § 9, `:239`).
  - `read_deadline_applies_while_handlers_are_active` — a connection with a live streaming handler that sends a partial frame loses its permit at the deadline and takes a strike.
  - `long_lived_handler_holds_no_permit` — with one permit and a streaming handler running, another connection's request completes.
- **Completion:** `cargo test -p kinhive-protocol` passes with no `#[ignore]`. `pnpm check:spec-links` lists `space_accept_loop.rs` with its link and skips `support.rs`. Timing tests derive their waits from the configured deadline and contain no bare sleeps used as synchronisation.

### Cross-check

| Requirement              | Tasks | Proving tests                                |
| ------------------------ | ----- | -------------------------------------------- |
| R1 wire text             | 1     | review against Tasks 2–5 constants           |
| R2 bounded deserializers | 2     | Task 2 unit tests                            |
| R3 FRAME-1/ALPN/codes    | 3, 6  | Task 3 unit tests; Task 7 budget tests       |
| R4 owned window, receipt | 4, 5  | Task 4 and Task 5 unit tests                 |
| R5 accept loop           | 6     | Task 7 starvation, deadline and permit tests |
| R6 loopback tests        | 7     | Task 7                                       |

---

## O — Out of Scope

Each item names where it belongs.

- **Concrete control-plane request variants and their order** (head subscription and quorum read, grant-window renewal and extension, key release, catalog, write submission): rung 3b (A27 § 1.3, `:50`). Catalog semantics also depend on #308 and #212 (A30 § 7, `:98-99`).
- **Production router mount** (`packages/backend/src/startup.rs:236-258`) and **`AuthHook` wiring** (`packages/backend/src/auth.rs:42`): rung 3b, together with the first concrete request (A27 § 1.3, `:51`). Choosing production values for the permit count, deadline, skew and budgets belongs there too, sized against #391.
- **Store-backed deny inputs and issuer state** (the app-side `DenyView` and window issuance records): rung 3b (A27 `:51`).
- **Byte-plane migration** — the shadow gate beside `blob_auth.rs`, its written disagreement definition and record, and the cutover criterion: rung 3b, made authoritative only after signed heads land (A27 § 9, `:244`).
- **Frozen receipt admission** to the coverage exchange, and the frozen envelope and bundle verifier: rung 3b and the frozen-Space work recorded in FZ (A27 `:53`; FZ `:117`).
- **`Store`** as a provider-minted contract: the storage-pooling work after rung 3 (A30 `:96`). It never enters a window.
- **Any spec ID.** Rung 3a changes no `specs/` file. The control-plane proof rule belongs in a new section of `specs/authorization.md` between § "Defence-in-Depth Layers" and § "Directional Trust Model" (`specs/authorization.md:306-318`). The byte-plane rule belongs in § "Blob-Level Authorization", amending AUTH-006 to AUTH-010 (`specs/authorization.md:53-61`). Both IDs are minted in rung 3b when the mounted code lands, and `node scripts/check-invariants.mjs --write` regenerates `specs/invariants.md`. `AUTH-044` from the closed PR is not reused (A27 § 6, `:204-212`).
- **Retiring `SpaceCapability`** (`packages/protocol/src/id.rs:80-85`): the backend migration off iroh-docs capabilities, which owns its callers (`packages/backend/src/doc_keys.rs:59-65`).
- **The `SpaceId` wording in `specs/space-identity.md:11,17,25`** and **the portable awk regex in `scripts/check-spec-ids.sh:47`**: separate lightweight changes with their own dated waivers (A27 § 5, `:194-195`). Either can land before or after rung 3a.
- **Filing the upstream `irpc` issue**: held by the owner. It is revisited when a public production mount is planned (A27 § 10, `:250`).

---

## N — Norms

- `spdd/template/backend-norms.md` applies to the crate. Use typed error enums (`thiserror`, or hand-written `Display` as in `packages/protocol/src/id.rs:45-58`). Never panic on peer input. `async` only where I/O happens, so the artefact verifiers are synchronous.
- The crate never imports `axum`, `rusqlite`, `iroh-docs`, `iroh-blobs` or the app's `domain` (OLD Safeguards, `OLD:332`).
- Every new test file under `packages/protocol/tests/` carries a `Spec:` line (`scripts/check-spec-links.sh:57-75`). Unit tests stay in their modules.
- Comments describe current behaviour. They contain no history and no rung narration.
- Commits: `SPDD: full`, `Story: #374`, `Instructions-Read:` naming this Canvas, the analysis records and `.github/instructions/backend.instructions.md`. Never `--no-verify`.
- The deadline is not a retry, and the loop schedules no retries, so the jitter rule for retries does not apply to it. If rung 3b adds reconnects, they carry jitter.
- Diagrams in `WIRE.md` are welcome where they beat prose (`docs/spdd-workflow-reference.md` § Visuals).

---

## S — Safeguards / Verification

### Safeguards

- No byte-plane code path parses, requests or caches a window or a receipt.
- No permit is held across a peer-controlled `.await` outside a deadline. No code path branches on the number of active handlers to choose whether to wait.
- A refused request reaches no handler and sends no payload byte. A rights value no implemented operation consumes is refused, never ignored.
- The rights types admit no Discover or Store bit. A receipt never carries Write.
- No production `Router` in `packages/backend/` mounts `SPACE_ALPN` in this rung.
- `/kinhive/space/0` stays pre-release. Proof and error-code enums are append-only from their first commit.
- No numeric operating value (permits, deadline, skew, budgets, window maximum encoding) is set as a default without an owner decision recorded in an analysis or on #374.

### Verification

| Command                                           | Evidence it yields                                                                                                                                                                      |
| ------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                         | The workspace, including the new modules, is formatted.                                                                                                                                 |
| `cargo clippy --workspace --tests -- -D warnings` | The crate and its tests compile without warnings. The backend still builds against the unchanged `id` exports.                                                                          |
| `cargo test -p kinhive-protocol`                  | Every unit test from Tasks 2–5 and every loopback test from Task 7 pass, including the starvation, deadline and both budget-closure tests.                                              |
| `pnpm check:spec-links`                           | Every `packages/protocol/tests/*.rs` except `support.rs` carries a `Spec:` line, and the run ends with `check-invariants.mjs` reporting no finding (`scripts/check-spec-links.sh:231`). |
| `node scripts/check-invariants.mjs --self-test`   | The invariant tooling still binds protocol tests, header citations and test-level citations as #607 and #609 specified.                                                                 |
| `pnpm test:backend:fast`                          | The backend unit suite is unaffected by the crate change.                                                                                                                               |

---

## Open questions

1. **Strike on an idle timeout.** `read_request_raw` waits for the next stream inside the permit-holding call (`irpc-1.0.0/src/rpc.rs:1821`), and the timeout cannot tell an idle connection apart from a stalled frame. Under the owner's rule, a connection whose only activity is a long-lived subscription would collect a strike at every deadline and eventually be closed. Should a timeout before any byte of a new request count as a strike? Options: (a) yes, as written; (b) no strike when the connection has an active handler, which reintroduces a dependence on `active_handlers` into strike accounting, though not into the deadline; (c) a separate idle budget. Until this is answered, Task 6 implements (a), and the test `read_deadline_applies_while_handlers_are_active` makes the consequence visible.
2. **"Reset the stream" on timeout.** When the read future is dropped, its streams are dropped inside it, and a dropped send stream finishes rather than resets (`irpc-1.0.0/src/rpc.rs:1841-1842`). The caller cannot reset a stream it never received. Options: (a) accept the finish and count the strike; (b) close the whole connection on a read-deadline timeout with the deadline code; (c) leave it to the upstream request in A27 § 10. Task 6 implements (a) until this is answered.
3. **Encoding constants the record leaves open.** These are the timestamp unit and width, the capability, line and receipt id widths, the path-scope bounds (number of prefixes, prefix length), the window and receipt domain tags, and how the twelve-month maximum is expressed in the timestamp unit. Task 1 proposes them in `WIRE.md`, and the owner confirms them on the PR before Tasks 4–5 merge.
4. **`Spec:` target for ID-less protocol tests.** Rung 3a mints no ID, but `check-spec-links.sh` requires a `Spec:` line in every protocol test file. Recommendation: `//! Spec: packages/protocol/WIRE.md § "<heading>"`, with no bracketed IDs. The resolver checks only `specs/` references and `check-invariants.mjs` ignores ID-less citations, and a precedent exists in `packages/backend/tests/event_store_tests.rs:3`. Rung 3b replaces it with `specs/authorization.md` citations when it mints IDs. The alternative is to cite § "Defence-in-Depth Layers" without IDs, which points at a section that does not describe this behaviour.
5. **Who signs the device certificate.** R8 `:3142` says "only the root issues it". R8's reading rule says devices are certified by `K`, not by `root_i` (R8 `:67`, `:3217`). Task 4 follows `K`. Confirm before the certificate format is fixed in `WIRE.md`.

> **Rung 3b (2026-12-10):** Q1 and Q2 are answered (a), and Q3 and Q5 are answered in the rung-3b Canvas § Owner answers; Q4 is discharged by its § A.6. The idle rule reopens if a server-initiated subscription lands.
