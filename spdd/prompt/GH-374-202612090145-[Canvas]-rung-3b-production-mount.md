# REASONS Canvas — Story #374 rung 3b: production mount of the Space control plane

| Field      | Value                                                                                                                                         |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| Canvas ID  | GH-374-202612090145-[Canvas]-rung-3b-production-mount                                                                                         |
| Story      | #374                                                                                                                                          |
| Status     | Draft — owner answers recorded 2026-12-10; for implementation                                                                                 |
| Analysis   | `spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md`, `spdd/analysis/GH-374-20261130-[Analysis]-discover-and-frozen.md` |
| Norms      | `spdd/template/backend-norms.md`                                                                                                              |
| Safeguards | `spdd/template/global-safeguards.md`                                                                                                          |

This Canvas supersedes Tasks 6–8 of § "Rung 3 — Space ALPN" in `spdd/prompt/GH-374-202611111117-[Feat]-protocol-crate-and-space-alpn.md` (Task 6 at `:260`, Task 7 at `:306`, Task 8 at `:315`). Those tasks survive only as design history: their `Mint` right, their `SessionCapabilityCache` and their session-scoped authority no longer apply. It also discharges the rung-3b items deferred by the `O` section of `spdd/prompt/GH-374-202612010132-[Canvas]-rung-3a-foundation.md`. The Canvas is normative for the rung-3b implementation, not for today's code: current behaviour is cited as evidence, and the rung is the target.

**Path convention.** Every citation was checked at `9ae398cf`. Paths are repo-relative. Short labels:

- **A27** = `spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md`
- **A30** = `spdd/analysis/GH-374-20261130-[Analysis]-discover-and-frozen.md`
- **FZ** = `spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md`
- **R8** = `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`
- **MS** = `spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md`
- **OLD** = `spdd/prompt/GH-374-202611111117-[Feat]-protocol-crate-and-space-alpn.md`
- **3A** = `spdd/prompt/GH-374-202612010132-[Canvas]-rung-3a-foundation.md`
- **MEM** = `spdd/prompt/GH-153-202611120230-[Feat]-memory-budget-coverage.md`

---

## R — Requirement

Rung 3b mounts the rung-3a Space protocol in the production router. It gives the control plane its first and only request in this rung, `WindowRenew`. It backs the verifier with real app-side stores: a deny snapshot and window-issuance records. It runs the byte-plane target rule as a shadow beside the authoritative projected-grant gate. It adds a pure admission predicate for frozen receipts, and it fixes the production values of the accept loop. The rung-3b scope is A27 § 1.3 (`:46-54`), as narrowed by the owner's answers (A27 § 9, `:234-246`) and by A30 (`:84-100`).

The rung is complete when:

1. **Request.** `SpaceRequest` exists with exactly one variant at position 0, `WindowRenew`. It carries the caller's `OwnedWindow` as proof and returns the grant's line set at the next cycle, length 1 in rung 3b (A.1).
2. **Mount.** `SpaceAcceptLoop<SpaceRequest, SpaceDispatch>` is mounted on `SPACE_ALPN` after the deny snapshot and the issuance store are rebuilt. `AuthHook` manages the ALPN, and control connections are demand-scoped (A.2).
3. **Deny snapshot.** One read model implements `DenyView`. It is rebuilt before the router accepts connections, updated on the append path, and fails closed. Every grant-removal path appends the grant's deny entry in the same batch (A.3).
4. **Issuance.** Window-issuance records and K-signed device certificates are stored. The cycle-0 window is minted at grant creation and delivered on the claim path. Renewal is idempotent per `(grant_id, epoch, cycle)` (A.3).
5. **Shadow.** The byte-plane shadow classifies every gate decision as a security disagreement, an expected divergence or agreement, and records the result in a bounded ring exposed as the `space_shadow` diagnostics member. It never changes a fetch outcome (A.4).
6. **Receipt admission.** `admit_coverage` exists, is tested at crate level and at its call site, and no request presents a receipt (A.5).
7. **Spec.** `§ Space Control Plane` is added to `specs/authorization.md`, with statements minted when the implementation lands and each bound to a named test. `specs/invariants.md` is regenerated in the same commit (A.6).
8. **Values.** The five production values live in `AppConfig` with documented defaults. The `permits` value is re-measured by the mount's C2 run; `read_deadline` and `strike_limit` are final, and the measured p95 is printed as evidence (A.7).
9. **Window format.** The amended window carries `grant_id` and `epoch`; the scope is the bounded plain/hashed entry set; an epoch that is not the grant's current one is refused (Task 0).

---

## E — Existing Context

### What rung 3a shipped

- The crate `packages/protocol` holds the modules `accept`, `bounded`, `frozen`, `id`, `owned`, `rights` and `wire` (`packages/protocol/src/lib.rs:10-16`). Its protocol dependencies are `iroh 1.6.0` and `irpc 1`, with no `iroh-blobs` (`packages/protocol/Cargo.toml:8-16`).
- Wire contract: `packages/protocol/WIRE.md`.
  - Status (`:5`) says the request variants are reserved for the release that mounts the protocol in a production router, and that the crate defines none of them.
  - The rest covers planes (`:11`), profiles (`:22`), ALPN (`:32`), FRAME-1 framing (`:37`), admission (`:49`), error codes 16–20 (`:60`), artefacts (`:72`), the device certificate ("Only `K` issues it", `:78-80`), the owned capability window (`:93`), the frozen receipt (`:120`), rights (`:139`) and bounds (`:158`).
- Accept loop: `packages/protocol/src/accept.rs`.
  - Types: `Proof` (`:34`), `Admitted` (`:55`), `Dispatch` (`:98`), `AcceptConfig` with no `Default` (`:122-160`), `SpaceAcceptLoop` (`:164`) and `new` (`:172`).
  - `Dispatch::required_right` sees only the operation (`:104`). A `None` right is refused with `OperationNotImplemented` before the proof is verified (`:191-192`).
  - A refused proof gets `ProofRefused` (`:203`, `:205`), and so does a `Proof::Frozen(_)` (`:209`).
- Owned artefacts: `packages/protocol/src/owned.rs`.
  - `space_public_key` (`:161`) and `DeviceCertificate` (`:168`), issued from the anchor secret (`:201`).
  - `OwnedWindowBody` (`:329`), whose line id, cycle and predecessor are at `:348-352`; `OwnedWindow` (`:360`) and `sign_window` (`:421`).
  - Deny inputs: `DenyKey` (`:444`), `DenyView` (`:454`), and `AllowAll` (`:460`), which must never be used in production.
  - Verification: `VerifiedWindow` (`:474`) and `verify_window` (`:501`).
- Frozen artefacts: `packages/protocol/src/frozen.rs`.
  - `ReceiptError` (`:25`), `FrozenReceiptBody` (`:64`) and `FrozenReceipt` (`:84`).
  - `sign_receipt` (`:106`) and `VerifiedReceipt` (`:125`).
  - `verify_receipt(receipt, expected_space, expected_root)` (`:152`) checks version, `(K, R)` binding and signature. It runs no clock, deny or holder check.
- Rights and bounds: `WindowRights` (`packages/protocol/src/rights.rs:103`), `ReceiptRights` (`:158`), and `BoundError`, `BoundedBytes`, `BoundedVec` (`packages/protocol/src/bounded.rs:23`, `:99`, `:149`). `SpaceId` is the 32-byte identity (`packages/protocol/src/id.rs:10-15`).
- Tests: `packages/protocol/tests/space_accept_loop.rs`, whose header (`:1-7`) carries `//! Spec: packages/protocol/WIRE.md § "Admission"`. The precedents this rung reuses are:
  - `refused_proof_reaches_no_handler_and_sends_no_payload`
  - `unimplemented_operation_is_refused_even_with_a_valid_window`
  - `frozen_receipt_is_refused_at_dispatch_in_rung_3a`
  - `quiet_connections_delay_a_valid_request_by_at_most_one_deadline`

### App surfaces the rung touches

- **Router.** `create_app_from_endpoint` (`packages/backend/src/startup.rs:168`) rebuilds the projection caches before it builds the router (`:213`). The router builder and its `.accept(...)` chain are at `:236-258`.
- **AuthHook.** `IROH_ALPNS` lists docs, blobs and gossip only (`packages/backend/src/auth.rs:42`). The hook has a mode (`:83`) and connection tracking (`:189`, `:288-290`). In Strict mode it checks for at least one active grant (`:265-283`).
- **Blob gate.** `authorize_blob_access` (`packages/backend/src/blob_auth.rs:356-388`) runs the projection query at `:367`, which is backed by `projected_peer_grants_for_node` (`packages/backend/src/store/projection_cache/queries.rs:196`).
- **Claim path.** The entitlement-claim ALPN is at `packages/backend/src/protocol/entitlement_claim.rs:49`, and `EntitlementClaimResponse` at `:73`. The path already binds the grantee and whitelists the joiner.
- **Space identity.** The share lifecycle derives the Space from the docs namespace (`packages/backend/src/services/share_service/lifecycle.rs:92`, `packages/backend/src/doc_keys.rs:50`). `packages/backend/src/doc_keys.rs:90-103` tests that this equals `NamespaceSecret::public_key()`, so the namespace secret is `K`'s signing material. The owner reaches it through `ShareMode::Write` (`packages/backend/src/services/share_service/invites.rs:125`).
- **Diagnostics.** `diagnostics_bundle` (`packages/backend/src/handlers/diagnostics.rs:133`) assembles the support bundle.

### Gaps

- No request variant exists, and nothing in production mounts the loop.
- No store implements `DenyView`; only `AllowAll` and test fixtures do.
- No window or device certificate is ever issued or held.
- The byte plane has only the projected-grant gate and no target-rule observation.
- No predicate admits a receipt to anything.
- `specs/authorization.md` has no control-plane section. The highest defined ID is AUTH-043 (`specs/authorization.md:118`).

### Anchored facts

- The two planes, per R8. R8 lists the control-plane components at `:897-905`, and windows, lines and revocation at `:1710-1725`. `Mint` is removed at `:3242-3250`. R6 is stated at `:3289`, and the projection query is retired at `:3335`.
- Signed heads. A signed head carries a `denied` NodeId projection (R8 `:426`); no head exists today.
- Frozen receipts. They bind `(K, R)` and are checked on the control plane only (FZ `:121-156`). Admission comes before any coverage exchange (FZ `:203-217`).
- Encoding sizes. The frame cap and its 16 MiB value, the frame layout and the decode tolerance come from MS `:101-102`, `:136`, `:156` and `:326`.
- C2 memory. The measured peak is 89.5 MB against a 128 MB budget (MEM `:205`), and the measurement command is at MEM `:198`.

---

## A — Approach

### A.0 Settled decisions — encode it, do not re-open

> - `irpc` 1.x, no fork; FRAME-1; no hand-written frame reader.
> - Owned-window rights are Fetch/Read/Write. `Serve` is retired (implied by Fetch), `Mint` is removed, `Discover` is withdrawn: catalog visibility is serving-node policy gated by Fetch.
> - The byte plane carries hash-addressed ciphertext with no capability on the wire; "hash is the capability" applies to the byte plane only. A frozen receipt is termless, signed by `K`, bound to `(K, R)`.
> - The byte plane stays shadow-only in rung 3b until signed heads exist, with a written disagreement definition and a cutover criterion.
> - Catalog admission (#308) and `Store` as a provider-minted contract stay outside #374's scope.

A.1–A.8 below are decided as well. Each section states the decision, the named alternative and why that alternative was rejected.

### A.1 Control-plane requests and append order

Rung 3b allocates exactly one request discriminant on `/kinhive/space/0`: **position 0 is `WindowRenew`**. The request carries the caller's current `OwnedWindow` as its proof and no other field. The response is the grant's **line set** at the next cycle — a `BoundedVec<OwnedWindow, 64>` — so a permanent position never has to widen its response type later. In rung 3b the set has length 1, because 3b mints one line per grant. Every future request is appended at the next free position and carries `Proof` first. Nothing is renumbered or reused.

These operations are deliberately not allocated in rung 3b:

| Operation                       | Owner                                                                              |
| ------------------------------- | ---------------------------------------------------------------------------------- |
| Head subscription / quorum read | Signed-head chain and manifest log, rung 4 / #451; quorum rule R8 § 14.5 (`:3274`) |
| Key release                     | Key service, rung 4 / #451                                                         |
| Catalog                         | Serving-node policy; admission #308, content view #212                             |
| Write submission                | Rung 4 Canvas § O re-homes it to #648 (W1 and remote writes)                       |

Rung 4 is specified by `spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md`; it takes head/quorum read, the manifest log and key release, while Canvas § O re-homes the rest (#648, #647, unowned).

Rules:

- **Who serves it.** Only a node holding the Space's `K` signing material serves `WindowRenew`. Every other node maps the operation to no right (`required_right` → `None`) and refuses it with `OperationNotImplemented`.
  - `required_right` sees only the operation (`packages/protocol/src/accept.rs:104`), so the mapping is chosen per node.
  - On an issuing node, a window whose line has no issuance record there (a foreign Space, a line opened elsewhere, or an `epoch` that is not the grant's current one) is reset with `ProofRefused` and gets no payload. That way an unknown Space and an invalid proof stay indistinguishable (P-CAP-08, R8 `:457`).
- **Right required.** `WindowRenew` requires `Fetch`, which every valid window rights set carries, so any live window holder can renew. A revoked grant, a stale epoch, a closed line or a denied window is refused with `ProofRefused`.
- **Idempotence.** Renewal is idempotent per `(grant_id, epoch, cycle)`. Presenting cycle `c` returns the whole line set at cycle `c+1` if it has already been issued; otherwise it issues that set once. It never mints past `c+1`, never issues a different set for the same key, and all lines of the grant advance in lockstep.
- **Expiry.** An expired window is not renewable. Extension after dormancy is a later operation and is deliberately not burned.
- **Error codes.** No new error code is allocated; the five rung-3a codes cover the request.
- **First window.** The first window (cycle 0) is minted at grant creation on the owner. It is delivered on the existing authenticated claim path, `EntitlementClaimResponse` (`packages/backend/src/protocol/entitlement_claim.rs:73`), the path that already binds the grantee and whitelists the joiner. In 3b one line is minted per grant, so the claim carries one window.
  - It travels as a new optional field, so an older joiner ignores it.
  - A re-claim of an existing grant mints nothing and returns the line's newest window.
  - The local join path stores the same artefact from the join outcome.
  - The Space ALPN never issues a first window, because a peer must hold one before it can connect.
- **Window contents.** Expiry follows the P-CAP-24 default of three months (R8 `:473`), capped at the line policy's date. Rights follow the grant: Read gives `{Fetch, Read}`, and Write gives `{Fetch, Read, Write}` with the write scope in § Owner answers 1: at most 64 entries in at most 4096 encoded bytes, a plain entry of at most 1024 bytes or a hashed entry of a `u16` depth plus a 32-byte chain hash. The whole window is bounded by `MAX_WINDOW_BYTES` (A.8). A whole-Space scope is the single hashed entry at depth 0 (A.8; Canvas derivation). The line policy is `until <date>` when the grant's entitlement expires, and `perpetual` otherwise. Renewal carries rights, scope, `grant_id` and `epoch` forward unchanged, because a line holds one set of rights (R8 `:1710-1725`).
- **Holder side.** The holder stores its newest window per line; in 3b one line per grant. It renews proactively at the two-thirds point (P-CAP-25, R8 `:474`) over a demand-scoped connection. Failed attempts retry on the existing jittered re-dial ladder (`packages/backend/src/backoff.rs`), so no new delay constant is introduced.

**Alternative rejected:** allocate all four deferred operations now, as stubs returning `OperationNotImplemented`. A permanent positional discriminant would encode an operation before its semantics exist, and a stub is indistinguishable on the wire from an implemented operation that refuses. The rung-3a rule is that an unimplemented operation is refused, not reserved.

```mermaid
sequenceDiagram
    participant H as Holder
    participant O as Owner node (holds K)
    participant D as Deny snapshot
    participant I as Issuance store
    H->>O: WindowRenew(proof = window at cycle c)
    O->>O: funnel: required_right = Fetch
    O->>D: verify_window (cert to K, grant, epoch, holder, interval, line, deny)
    alt revoked grant, stale epoch, denied, closed or unknown line
        O-->>H: reset ProofRefused, no payload
    else verified
        O->>I: lookup (grant, epoch, c+1)
        alt already issued
            I-->>O: line set at c+1
        else not yet issued
            O->>I: issue the set once (same batch as its records)
        end
        O-->>H: BoundedVec<OwnedWindow, 64> at cycle c+1 (length 1 in 3b)
    end
```

### A.2 Production mount, `AuthHook` wiring, connection lifecycle

Mount `SpaceAcceptLoop<SpaceRequest, SpaceDispatch>` in the router builder (`packages/backend/src/startup.rs:236-258`), after the deny snapshot and the issuance store are rebuilt. Add `SPACE_ALPN` to `IROH_ALPNS` (`packages/backend/src/auth.rs:42`) and to the builder's `.accept(...)` chain. Both rebuilds must complete before the router spawns. An empty share index already denies, but an empty deny snapshot would admit, so ordering is the fail-closed guarantee here.

`AuthHook` stays defence-in-depth:

- In Strict mode, the existing whitelist and the "at least one active grant" check (`packages/backend/src/auth.rs:265-283`) apply to the Space ALPN too. A window never bypasses `AuthHook`.
- In Open mode, the window is the authority and the funnel decides every request.

**Control connections are demand-scoped.**

- A client opens a connection, performs its exchanges and closes it.
- The server holds no keepalive request and no server-initiated subscription in rung 3b.
- An idle connection collects one strike per read deadline and closes at the strike limit.
- A revoked peer's next request is refused by the funnel. In Strict mode, `AuthHook::disconnect_peer` also closes tracked connections.
- No new connection cap is added. The absence of an inbound rate limit or connection cap is the named residue in AUTH-042 (`specs/authorization.md:230`), and it stays there.

**Confirmed by the owner on 2026-12-10.** Demand-scoped connections are the policy; rung-3a Q1 and Q2 are answered (a) for this scope: an idle timeout counts a strike, and a dropped read future lets the stream finish and counts the strike. `read_deadline = 10 s` and `strike_limit = 6` are final. A future server-initiated subscription reopens the idle rule.

**Alternative rejected:** persistent connections with a keepalive request. It burns a permanent discriminant on a message with no authority semantics, and it reintroduces the idle/active-handler ambiguity the rung-3a loop deliberately removed.

### A.3 App-side stores and projections

**Deny-input snapshot.**

- **One read model.** It sits behind the `DenyView` trait (`packages/protocol/src/owned.rs:454`). It is rebuilt from the owner's event store at startup, before the router accepts connections. It is updated in the same `emit_strict` batch that appends the revocation events (`packages/backend/src/store/event_emitter.rs:78`), so a refresh never trails the event that caused it. A load error fails it closed. Production never uses `AllowAll`.
- **Entries.** Entries are `DenyKey`s (`packages/protocol/src/owned.rs:444`): a closed grant (`grant_id`), a closed grant line (line id), a revoked window (capability id) and a retired owner device (device key). The snapshot also carries each grant's current `epoch`, so a window whose epoch is not current is refused. There is also a NodeId projection for the byte-plane shadow (A.4), labelled by input.
- **Grant removal.** Every existing grant-removal path that removes a peer's grant for a Space appends one grant entry (`grant_id`) to the snapshot in the same event batch. No rung-3b path emits a line entry; lines are not user-facing. This is the batch rule AUTH-043 already carries (`specs/authorization.md:118`).
- **Device entries.** No rung-3b path emits a device deny entry. The device-key input exists for the verifier and for the later owner-device retirement lifecycle.
- **Growth law.**
  - In rung 3b a closed line is a line of a revoked grant; the grant entry denies it. A line entry exists only as a verifier fixture input, and no rung-3b path emits or prunes one. If a later per-line lifecycle emits one, it is pruned once the last issued window's `expiry + skew` has passed, because the verifier accepts a window until then (P-CAP-28, R8 `:477`; WIRE.md § Artefacts).
  - There is one grant entry per revoked grant, and one current-epoch row per active grant. A grant entry is pruned once every line of that grant has expired plus `skew`; the epoch row drops with the grant.
  - Device entries persist while a device is retired.
  - Only the owner's own revocation events add entries, and each maps to a grant that existed.
  - A failed rebuild refuses startup (fail closed), matching `rebuild_blob_share_index`.

**Alternative rejected:** a per-request database query inside the verifier. The 3a verifier is pure and takes its inputs as arguments. A store query on the accept path couples verification to SQLite latency and breaks the pure-verifier shape.

**Window-issuance records.**

- **Rows.** There is one row per issued window: anchor, holder, rights, write scope (the signed entries only), `grant_id`, `epoch`, line id, cycle, capability id, `not_before`, `expiry`, predecessor, line policy (`perpetual` or `until <date>`) and the signed artefact.
- **Grant record.** The grant record holds the plaintext scope once, for UI and audit; window rows keep only the signed entries (A.8). The plaintext is never copied per window row.
- **Device certificates.** There is one device certificate per `(Space, endpoint key)`, signed by `K` (owner answer 3, 2026-12-10), provisioned on first issue and stored with the records. A node that cannot obtain `K`'s signing material (it holds only a Read capability) does not issue.
- **Derived state.** `active`, `dormant` and `closed` are derived from the records plus the deny snapshot. There is no line-state row (P-CAP-29, R8 `:478`).
- **Retention.** Expired windows are kept 90 days by default and then archived out of hot state (P-CAP-29).
- **Idempotence.** There is at most one line set per `(grant_id, epoch, cycle)`. Concurrent renewals serialise on the grant, and a re-request returns the already-issued set.
- **Growth.** Growth is bounded by cycles, not requests. The minimum window (7 days) bounds a line to about 52 cycles per year, and retention bounds the total.
- **Event sourcing.** Records are event-sourced. They live on a per-grant stream with issued and closed events, plus a device-certificate event; the names are the implementation's choice. A reducer and a projection follow the house pattern.

**Alternatives rejected:**

- Stateless renewal from the presented window alone. It cannot refuse a closed line, cannot prevent two line sets in one cycle, and cannot carry the line policy.
- A stored line-state machine. The state is derivable from records the design keeps anyway.

### A.4 Byte-plane shadow

The projected-grant gate stays authoritative (`packages/backend/src/blob_auth.rs:356-388`); nothing in rung 3b changes a fetch outcome. The shadow computes the target rule beside the gate and records disagreements.

- **Inputs.**
  - The requester NodeId.
  - The deny input: the app's revocation projection by NodeId, which is the closest available stand-in for the head's `denied` projection (R8 `:426`). It is labelled `input=revocation-projection`.
  - When signed heads land, the same seam reads `input=newest-held-head`, and nothing else changes.
- **Target rule (stand-in).** Allow, unless the requester is on the deny input of every Space whose content references the hash. With a hash reachable from several Spaces, this mirrors the gate's any-share-allow shape: the requester is denied only when every referencing Space denies it. Cross-Space reach is the AUTH-042 residue (`specs/authorization.md:230`).
- **Disagreement definition** (verbatim):
  - **Security disagreement:** the gate allows and the target rule denies (the requester is on the deny input). Zero tolerated at cutover.
  - **Expected divergence:** the gate denies and the target rule allows; reason tags `no-projection` (the peer holds no grant) and `no-head` (no deny input was held). Counted, never acted on in rung 3b.
  - **Agreement:** both allow or both deny; counted only.
- **Mapping and faults.** A gate store error is a fault, not a class. It is counted apart.
- **Record.** The shadow keeps a bounded in-memory ring: counters per class and reason, plus the last N samples. It is exposed as a `space_shadow` member of the diagnostics bundle (`packages/backend/src/handlers/diagnostics.rs:133`). There is no new HTTP route and no per-request log line. N is chosen at implementation and recorded on #374 together with the measured member size.
- **Liveness.** Serving stays independent of control-plane liveness. The shadow never delays or blocks a fetch, and the gate decides before the comparison runs. The sample is handed off without blocking, and an overflow drops the sample and counts the drop.

**Cutover criterion — explicitly NOT part of rung 3b.** The target rule becomes authoritative only after all three of the following hold. Cutover is its own card.

1. Signed heads exist, and the input is `newest-held-head`.
2. A bound fixture battery passes: `shadow_never_changes_the_gate_outcome`, `shadow_classifies_a_denied_holder_as_a_security_disagreement` and `shadow_classifies_a_non_grant_holder_as_an_expected_divergence_no_projection`.
3. A stated window of production traffic — 14 consecutive days on both deployments — shows zero security disagreements, and every expected divergence is attributable to `no-projection` or `no-head`.

**Alternative rejected:** make the target rule authoritative now. Before signed heads, "the newest head" is nobody's attested state. Enforcing it would either trust an unsigned input or add the central checker R8 rejects (the owner's answer, A27 § 9 Q3, `:244`).

```mermaid
flowchart LR
    subgraph R3B[Rung 3b — shadow only]
        F[Blob fetch] --> G{Projected-grant gate}
        G -->|authoritative| R[Reply]
        G -->|after decision, non-blocking| S[Target rule + deny input]
        S --> A[Security disagreement]
        S --> B[Expected divergence]
        S --> Q[Agreement]
        A --> D[(space_shadow ring)]
        B --> D
        Q --> D
    end
    D -.-> C[Cutover card: signed heads + battery + 14 days]
```

### A.5 Frozen receipt admission

Rung 3b adds one pure admission predicate over the existing receipt verifier: `admit_coverage(receipt, expected_space, expected_root) -> Result<VerifiedReceipt, ReceiptError>`. It is exactly the offline `(K, R)` verification (`packages/protocol/src/frozen.rs:152`) plus the local "this node holds the publication" check.

- It is tested at the crate level and at the call site. The backend resolves the expected `(K, R)` from publications it holds; in rung 3b it holds none, so production refuses every receipt and the call-site test supplies a fixture.
- No coverage-exchange request variant is allocated. The receipt stays refused at dispatch (no operation consumes it in 3b), and it is never presented on the byte plane.
- What waits for #603: the coverage-report request, its report format, the report interval and window constants, the union view, and the sole-holder alert thresholds. #603's Canvas owns those and appends its request when it lands.

**Alternative rejected:** burn a `CoverageReport` discriminant now. #603 has not settled the report shape or its clock parameter, and a permanent positional discriminant on an undesigned message is irreversible.

### A.6 Spec promotion

A new section `## § Space Control Plane` goes in `specs/authorization.md`, inserted between `§ Defence-in-Depth Layers` (`specs/authorization.md:306`) and `§ Directional Trust Model` (`specs/authorization.md:318`). Its statements are minted from the next free ID after AUTH-043, at implementation time only. Nothing is minted by this Canvas.

| Planned ID (minted when the implementation lands) | Statement                                                                                                                                                                                                                                                                                                         | Bound test                                                                                                                                                                                                                                                                      |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| AUTH-044                                          | Control-plane proof before payload: every `/kinhive/space/0` control stream carries an owned window first. It verifies (certificate to `K`, grant, epoch, holder = TLS peer, interval with skew, line shape, deny inputs, required right) before any handler runs or any payload byte leaves.                     | `space_control_plane.rs`: `refused_window_reaches_no_handler_and_sends_no_payload`                                                                                                                                                                                              |
| AUTH-045                                          | An operation no implemented variant consumes is refused with `OperationNotImplemented`; a verified right is never stored as session authority beyond the request it admitted.                                                                                                                                     | `space_control_plane.rs`: `renewal_on_a_non_issuing_node_is_not_implemented`                                                                                                                                                                                                    |
| AUTH-046                                          | Renewal issues at most one line set per `(grant_id, epoch, cycle)`, only to the grant's holder, and never for a revoked grant, a stale epoch or a closed line; neither the grant nor the line reopens.                                                                                                            | `space_control_plane.rs`: `renewal_is_idempotent_per_grant_epoch_cycle`, `closed_line_is_never_renewed`                                                                                                                                                                         |
| AUTH-047                                          | The byte-plane shadow computes the target rule beside the projected-grant gate, records security disagreements and expected divergences with their input label, and never alters the gate's outcome.                                                                                                              | `blob_auth_security.rs`: the three A.4 fixtures                                                                                                                                                                                                                                 |
| AUTH-048                                          | A frozen receipt is admitted only to the coverage exchange's admission predicate, verified offline against the expected `(K, R)`; it is never presented on the byte plane.                                                                                                                                        | crate `admit_coverage_*` tests and `space_control_plane.rs`: `receipt_is_refused_at_dispatch`                                                                                                                                                                                   |
| AUTH-049                                          | A write scope is a bounded set of entries: a plain canonical path prefix of at most 1024 bytes, or a `u16` depth plus a 32-byte chain hash that covers the subtree rooted at exactly that path; a window carries at most 64 entries in at most 4096 postcard bytes, and a whole-Space scope is the depth-0 entry. | crate `owned.rs` tests: `scope_over_64_entries_or_4096_bytes_is_rejected_before_allocation`, `plain_entry_over_1024_bytes_is_rejected`, `plain_prefix_matches_on_component_boundary_only`, `hashed_entry_covers_exactly_its_subtree`, `depth_zero_entry_covers_the_whole_space` |
| AUTH-050                                          | A grant carries `grant_id` and `epoch`; revoking a grant is one deny entry by `grant_id`, and a window whose epoch is not the grant's current epoch is refused.                                                                                                                                                   | crate `owned.rs`: `stale_epoch_is_refused`, `unknown_grant_is_refused`; `space_control_plane.rs` (Task 2): `revoked_grant_denies_every_line`                                                                                                                                    |

- The test names above are the implementation's targets. They are not existing tests. AUTH-049 binds the Task 0 crate tests; AUTH-050 binds the Task 0 crate tests and the Task 2 backend test `revoked_grant_denies_every_line`; all IDs are minted in Task 8. The `closed_line_*` tests use fixture line entries; 3b has no producer for a line closure (A.3).
- Crate-level tests carry a `Spec:` line naming `specs/authorization.md`, the new section heading and the bracketed statement ID, the shape `packages/backend/src/services/revocation_service.rs:7` already uses for AUTH-041; backend tests do likewise. The new backend test file is `packages/backend/tests/space_control_plane.rs`; the shadow extends `packages/backend/tests/blob_auth_security.rs`.
- The `WIRE.md § "Admission"` spec headers of `packages/protocol/tests/space_accept_loop.rs` (`:1-7`) are replaced with the new section, a change 3A deferred to this rung.
- Run `node scripts/check-invariants.mjs --write` in the same commit as the spec edit (`scripts/check-invariants.mjs:35`), because the generated `specs/invariants.md` copies the statement text. `pnpm check:spec-links` stays green; protocol tests are scanned as test files (`scripts/check-invariants.mjs:224`, `scripts/check-spec-links.sh:28`, `:57-75`).
- Do NOT amend AUTH-006/007 (`specs/authorization.md:57-63`) in rung 3b. They state the enforced rule; the target rule gets its own ID at cutover, not now.

**Alternative rejected:** mint the byte-plane target rule now. The living spec describes current behaviour, and a statement about a rule that is not enforced would be false.

### A.7 Production values

| Constant        | Value | Derivation and measurement                                                                                                                                                                                                                                                 |
| --------------- | ----- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `permits`       | 2     | C2 budget 128 MB minus the measured C2 peak 89.5 MB leaves 38.5 MB; 2 × 16 MiB = 32 MiB fits, 3 × 16 MiB = 48 MiB does not. Re-measured by the mount's C2 run (baseline → after → growth, sampled on a node process); if headroom falls below 32 MiB the value drops to 1. |
| `read_deadline` | 10 s  | Final at 10 s (owner answer 2, 2026-12-10). Sized for the p95 control-plane RTT on the two-host deployment (≥ 5 × p95, floor 5 s, ceiling 30 s); the measured p95 is recorded on #374 as evidence, not as a trigger.                                                       |
| `strike_limit`  | 6     | 6 × 10 s = 60 s worst-case permit hold before close.                                                                                                                                                                                                                       |
| `decode_limit`  | 32    | 4 × `strike_limit` plus headroom for a newer peer's unknown discriminants; FRAME-1 tolerance.                                                                                                                                                                              |
| `skew`          | 300 s | 5 min, under 0.05 % of the 7-day minimum window; covers clock drift. Not a memory constant.                                                                                                                                                                                |

- **Memory-sized.** Only `permits` is sized by the memory budget (C2, MEM `:198`, `:205`; the frame cap is MS `:136`).
- **DoS and latency.** `read_deadline`, `strike_limit`, `decode_limit` and `skew` are DoS or latency constants, each with its own derivation above.
- **Where they live.** All five live in `AppConfig`, with these documented defaults, and they appear in the effective-config view (`packages/backend/src/config.rs:279`). `AcceptConfig` keeps no `Default` impl (`packages/protocol/src/accept.rs:122-160`).
- **Other values.** The only other values the rung uses are the rung-3a artefact constants and the R8 rule values cited by ID (P-CAP-24, P-CAP-25, P-CAP-29).

**Alternative named:** `permits = 1` (16 MiB, 22.5 MB headroom). It is safe, but it serialises two peers, and one quiet connection then delays a valid request by a full deadline. It is rejected unless the measurement forces it.

### A.8 The amended window format

The owner's answer in § Owner answers 1 replaces the rung-3a scope and adds `grant_id`/`epoch`; the other constants are as shipped. This section records the Canvas derivations and the Task 0 proposals; it is not a second source of owner words.

**Canvas derivations.**

- The whole-Space scope is the single hashed entry at depth 0 (`h_0`). The empty component sequence is the root; the encoding has one canonical form: an empty plain prefix is rejected at decode, and a depth-0 entry whose hash is not `h_0` is malformed. Issuance emits it as the sole entry for a whole-Space grant.
- The original 128-byte fixed bound cannot hold: anchor (32) + holder (32) + window signature (64) already total 128 B, before the certificate, the ids and the timestamps. The owner confirmed the reading as option (a): 4096 B is the scope bound, and the whole window is capped by `MAX_WINDOW_BYTES`.
- `MAX_WINDOW_BYTES`: the fixed field maximum is about 578 bytes (anchor, holder, the certificate's own fields, the ids, the timestamps, the predecessor and the extension option, the window signature) plus 4096 bytes of scope plus the scope framing. The proposed cap is 5120 bytes (5 KiB), asserted by a test and recorded on #374. The claim payload cap is 64 KiB (`packages/backend/src/protocol/entitlement_claim.rs:56`), so one maximal window fits; a full 64-line set does not, which is why 3b mints one line per grant.
- 3b mints one line per grant and renews the set of length 1; multi-line issuance and delivery are rung 4.
- Epoch: `u64`, starts at 0; no rung-3b path bumps it; the verifier accepts only `epoch == current`. The owner's "older" is read as "not current": a newer epoch cannot be valid because the grant's current epoch is the latest, and an unknown grant is refused. A window that has gone stale cannot renew; the re-issue path after an edit is rung 4.
- The format amendment is its own protocol PR (Task 0) before the mount; this Canvas is not that PR.

**Chain-hash proposal for Task 0 (confirm on that PR).**

- `H`: BLAKE3-256 (would become a direct dependency; already in the lock) or SHA-256.
- `len`: `u32` little-endian.
- Components: the canonical wire components as bytes — the sync grammar rejects non-UTF-8 (`packages/backend/src/sync/safe_path.rs:135`); each component is valid UTF-8, length-prefixed, at most 1020 bytes (`MAX_SEGMENT_BYTES`, `:30`), non-empty, with no `.`/`..` and no NUL; hash the UTF-8 bytes.
- Maximum depth: 256 (`MAX_DEPTH`, `packages/backend/src/sync/safe_path.rs:36`); the total path bound is 16 KiB (`MAX_PATH_BYTES`, same file).
- `h_0 = H("kinhive/write-scope/v1")`, 32 bytes; whether `h_0` binds the anchor is an option. The owner's word was "fixed"; a fixed value gives the same hash for the same path in every Space, so a guessable name can be brute-forced. Do not describe hashed entries as confidential.
- Coverage: a hashed entry covers the subtree rooted at exactly that path; a plain entry matches on component boundaries only (`/a/b` never covers `/a/bc`); the verifier checks `(i, h_i)` for every depth `i` from 0 to the request path's depth.
- Version: the window stays version 1, amended in place at birth — pre-release, no peers, and WIRE.md's "adding a field requires a new version" is satisfied because the field set is fixed from the first release.

## S — Steps / Tasks

### Task 0 — Format amendment (its own protocol PR)

**Prerequisite of Tasks 2–4.** The issue is filed when this Canvas is approved; the PR lands before the mount.

- **Files:** `packages/protocol/src/owned.rs`, `packages/protocol/src/bounded.rs` (a scope type), `packages/protocol/WIRE.md`, `packages/protocol/tests/space_accept_loop.rs` (fixtures).
- **Fields:** add `grant_id: [u8; 16]` and `epoch: u64` to the window body. Epoch starts at 0 and no rung-3b path bumps it; the verifier accepts only `epoch == current`, and an unknown grant, an older epoch or a newer epoch is `ProofRefused` (fail closed, P-CAP-08).
- **Scope:** a tagged union of entries, at most 64 entries and at most 4096 postcard bytes, checked before allocation; a plain entry is a canonical path prefix of at most 1024 bytes; a hashed entry is a `u16` depth plus a 32-byte chain hash, required above 1024 bytes and allowed for any entry. `MAX_WINDOW_BYTES` is computed as the fixed field maximum plus 4096 plus scope framing (5 KiB proposed) and asserted by a test.
- **Chain hash:** implement the A.8 proposal for `H`, `len`, components, maximum depth, `h_0` and coverage, after the values are confirmed on this PR.
- **Deny:** `DenyKey::Grant([u8; 16])` and `DenyView::current_epoch(grant_id) -> Option<u64>` (or an epoch argument to `verify_window`); `VerifiedWindow::covers(path)` replaces the plaintext `write_scope()` accessor.
- **WIRE.md:** the owned-window field list, the verification-order paragraph (`packages/protocol/WIRE.md:116`), which gains the grant-deny and epoch steps, and the Bounds rows for the scope.
- **Version:** v1 amended in place at birth (A.8).
- **Tests:** `scope_over_64_entries_or_4096_bytes_is_rejected_before_allocation`, `plain_entry_over_1024_bytes_is_rejected`, `plain_prefix_matches_on_component_boundary_only`, `hashed_entry_covers_exactly_its_subtree`, `depth_zero_entry_covers_the_whole_space`, `stale_epoch_is_refused`, `unknown_grant_is_refused`.
- **Completion:** the crate encodes and verifies the amended format, and these tests pass.

### Task 1 — Production values in `AppConfig`

- **Files:** `packages/backend/src/config.rs`.
- **Shape:** add the five A.7 constants, with env overrides and documented defaults, and list them in the effective-config view (`packages/backend/src/config.rs:279`). Build `AcceptConfig` from them explicitly.
- **Tests:** a config unit test asserts the five defaults and that `AcceptConfig` is built from `AppConfig`.
- **Completion:** the five values are read from `AppConfig`, and none is hard-coded at the mount.

### Task 2 — Deny-input snapshot

- **Files:** a new deny-snapshot model under `packages/backend/src/store/`; `packages/backend/src/store/event_emitter.rs` (refresh step); `packages/backend/src/services/revocation_service.rs` (removal batch); `packages/backend/src/startup.rs` (rebuild before `:258`); `packages/backend/tests/space_control_plane.rs` (the deny tests).
- **Shape:** an in-memory `DenyView` implementation keyed by `DenyKey`, plus the NodeId projection labelled `input=revocation-projection` and the grant-epoch lookup from Task 0. It is rebuilt from the event store after the projection caches (`packages/backend/src/startup.rs:213`), and a failed rebuild returns an error. Every grant removal appends the grant-closed event and its `grant_id` deny entry in the same `emit_strict` batch. Pruning follows P-CAP-28 with the skew allowance.
- **Tests:** `deny_snapshot_rebuild_failure_refuses_startup`, `grant_removal_denies_the_grant_in_the_same_batch`, `revoked_grant_entry_is_pruned_after_its_last_window_expires`, `revoked_grant_denies_every_line`, `grant_epoch_is_carried_by_the_snapshot`.
- **Completion:** no production path constructs `AllowAll`, and every removal path denies the grant.

### Task 3 — Issuance records, cycle-0 delivery, holder storage

**Prerequisite:** Task 0. Task 3 mints cycle-0 windows in the amended format, one line per grant.

- **Files:** a reducer under `packages/backend/src/domain/` and a projection under `packages/backend/src/store/`; a window service under `packages/backend/src/services/`; `packages/backend/src/protocol/entitlement_claim.rs`; `packages/backend/src/services/invite_service.rs` and `packages/backend/src/services/join_service.rs` (holder side).
- **Shape:** issuance records and device certificates as described in A.3, with the plaintext scope stored once on the grant record. The cycle-0 window is minted in the same batch as the grant's creation on the claim path and returned in a new optional field of `EntitlementClaimResponse`. A re-claim returns the newest window and mints nothing. The local join path stores the same artefact. The holder appends the window to its own event store, with a newest-window-per-line projection. One maximal window (about 4.7 KiB) fits the 64 KiB claim payload; multi-line delivery waits for rung 4.
- **Tests:** `grant_creation_mints_cycle_zero_once`, `claim_response_carries_the_window_and_old_joiners_ignore_it`, `largest_window_fits_the_claim_payload_cap`, `read_only_node_does_not_issue`, `local_join_stores_the_same_window`, `grant_record_keeps_the_plaintext_scope_once`.
- **Completion:** every new grant has one line and a cycle-0 window on both sides.

### Task 4 — `SpaceRequest`, `WindowRenew`, `SpaceDispatch`, holder renewal

- **Files:** a new request module in `packages/protocol/src/` (position 0 `WindowRenew`, response `BoundedVec<OwnedWindow, 64>`); `packages/protocol/WIRE.md` (Status `:5` and a requests table); a new `SpaceDispatch` in `packages/backend/src/protocol/`; the window service from Task 3, plus the holder renewal driver.
- **Shape:** `required_right` returns `Some(Fetch)` on an issuing node and `None` elsewhere. The handler serialises on the grant, returns the whole set at `c+1` if it already exists, and otherwise issues it once. A revoked grant, a stale epoch or an unknown line gets `ProofRefused` with no payload. The holder renews at the two-thirds point, demand-scoped, retrying on the jittered ladder; in 3b the set has length 1.
- **Tests:** crate `window_renew_is_position_zero`; backend `renewal_is_idempotent_per_grant_epoch_cycle`, `renewal_returns_the_whole_line_set`, `closed_line_is_never_renewed`, `expired_window_is_not_renewable`, `renewal_on_a_non_issuing_node_is_not_implemented`, `unknown_line_is_refused_like_a_bad_proof`, `stale_epoch_is_refused`, `holder_renews_at_two_thirds_with_jitter`.
- **Completion:** the A.1 sequence holds end to end on two nodes.

### Task 5 — Mount and `AuthHook`

- **Files:** `packages/backend/src/startup.rs` (`:236-258`), `packages/backend/src/auth.rs` (`:42`).
- **Shape:** add `SPACE_ALPN` to `IROH_ALPNS` and to `.accept(...)`, after the Task 2 and Task 3 rebuilds. Use the Strict-mode grant check unchanged.
- **Tests:** `refused_window_reaches_no_handler_and_sends_no_payload`, `strict_mode_rejects_a_non_whitelisted_window_holder`, `revoked_peer_next_request_is_refused`, `idle_control_connection_closes_at_the_strike_limit` (precedent: `quiet_connections_delay_a_valid_request_by_at_most_one_deadline`).
- **Completion:** the C2 run passes inside the budget, and the measured `permits` headroom and `read_deadline` p95 are recorded on #374.

### Task 6 — Byte-plane shadow and diagnostics

- **Files:** a new shadow module in `packages/backend/src/`; `packages/backend/src/blob_auth.rs` (a hand-off after the decision, for single and batch requests); `packages/backend/src/handlers/diagnostics.rs` (the `space_shadow` member); the members table of `specs/api-surface.md` § Diagnostics Bundle (no new ID).
- **Shape:** as in A.4. The hand-off is non-blocking, and the gate's equal-work property (AUTH-021, `specs/authorization.md:63`) is preserved.
- **Tests:** `shadow_never_changes_the_gate_outcome`, `shadow_classifies_a_denied_holder_as_a_security_disagreement`, `shadow_classifies_a_non_grant_holder_as_an_expected_divergence_no_projection`, `space_shadow_member_is_bounded`.
- **Completion:** the bundle carries `space_shadow`, and no fetch outcome differs with the shadow enabled.

### Task 7 — `admit_coverage`

- **Files:** `packages/protocol/src/frozen.rs` and its backend call site.
- **Shape:** as in A.5. It is pure, has no clock, and is not wired to any request.
- **Tests:** crate `admit_coverage_accepts_the_expected_space_and_root`, `admit_coverage_refuses_a_foreign_root`; backend `node_without_the_publication_admits_no_receipt`, `receipt_is_refused_at_dispatch`.
- **Completion:** both levels are green, and `Proof::Frozen` is still refused at dispatch.

### Task 8 — Spec section and gates

- **Files:** `specs/authorization.md`, `specs/invariants.md` (generated), the `packages/protocol/tests/space_accept_loop.rs` header, and `packages/protocol/WIRE.md` (Status and § Admission).
- **Shape:** as in A.6, with all edits in the same commit. Add one sentence to `WIRE.md` § Admission: control connections are demand-scoped; an idle connection collects one strike per read deadline and closes at the strike limit. AUTH-049 and AUTH-050 bind the Task 0 crate tests, and AUTH-050 also binds the Task 2 backend test. `frozen_receipt_is_refused_at_dispatch_in_rung_3a` may lose its rung narration when it is bound.
- **Tests:** every statement names its bound test, and `pnpm check:spec-links` passes.
- **Completion:** the invariant index is fresh, and no `Spec:` line points at `WIRE.md § "Admission"`.

### Cross-check

| Requirement          | Tasks | Proving tests                                                                                                   |
| -------------------- | ----- | --------------------------------------------------------------------------------------------------------------- |
| R1 request           | 4     | `window_renew_is_position_zero`, `renewal_is_idempotent_per_grant_epoch_cycle`                                  |
| R2 mount             | 5     | `refused_window_reaches_no_handler_and_sends_no_payload`, `strict_mode_rejects_a_non_whitelisted_window_holder` |
| R3 deny snapshot     | 2     | `deny_snapshot_rebuild_failure_refuses_startup`, `grant_removal_denies_the_grant_in_the_same_batch`             |
| R4 issuance          | 3, 4  | `grant_creation_mints_cycle_zero_once`, `closed_line_is_never_renewed`                                          |
| R5 shadow            | 6     | the three A.4 fixtures                                                                                          |
| R6 receipt admission | 7     | `admit_coverage_refuses_a_foreign_root`, `receipt_is_refused_at_dispatch`                                       |
| R7 spec              | 8     | `pnpm check:spec-links`, `check-invariants` freshness                                                           |
| R8 values            | 1, 5  | config defaults test, C2 run                                                                                    |
| R9 window format     | 0     | `stale_epoch_is_refused`, `depth_zero_entry_covers_the_whole_space`                                             |

---

## O — Out of Scope

Each item names where it belongs. The format amendment is Task 0: a prerequisite, not out of scope.

- **Rung 4 / #451.** Head subscription and quorum read, the signed-head chain and the manifest log; key release and write submission; restricting issuance to certified owner devices (P-CAP-35); any grant edit (epoch bump), atomic line-set re-issuance after an edit and its delivery to the holder; requests that present a path; cross-line moves and the two-window proof shape; backfilling windows for grants created before the mount. Rung 4 is specified by `spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md`; these deferrals now point at it.
- **Elsewhere:**
  - Catalog admission: #308. Content view: #212.
  - The coverage-report request, its constants, the union view and sole-holder alerts: #603.
  - Byte-plane cutover, moving the target rule into the crate (R8 `:897-905`), and the target-rule spec ID: the cutover card.
  - `Store` as a provider-minted contract: outside #374 (A30 `:84-100`).
- **Later operations.** Extension after dormancy (P-CAP-27) and owner-device retirement each get their own later operation.
- **Per-Space window configuration.** Configuring the window per Space or per grant within P-CAP-24's range is a later card.
- **Connection limits.** An inbound rate limit or connection cap stays the AUTH-042 residue.

---

## N — Norms

- Follow `spdd/template/backend-norms.md` and `.github/instructions/backend.instructions.md`. Services follow `.github/instructions/services.instructions.md`, so no HTTP type enters a service.
- Event sourcing: issuance, grant closure and holder storage go through `emit_strict`, pure reducers and projections. Removal stays funnelled through the revocation service.
- The protocol crate imports no axum, rusqlite, iroh-docs, iroh-blobs or app domain type.
- Every retry or re-dial delay carries jitter, using the existing ladder.
- Code comments describe current behaviour, not rung history.
- Commits carry `SPDD: full`, `Story: #374` and `Instructions-Read:` trailers, co-commit Canvas updates via `/spdd-sync`, and never use `--no-verify`.

---

## S — Safeguards / Verification

### Safeguards

- No fetch outcome changes in rung 3b.
- No window bypasses `AuthHook`.
- No `AllowAll` is used in production.
- The router never accepts before the deny snapshot is loaded.
- No discriminant is allocated beyond position 0.
- No spec ID is minted before its test exists.
- AUTH-006/007 are untouched.
- No constant is introduced beyond A.7, the rung-3a artefacts as amended by Task 0's confirmed proposals, and the R8 values cited by ID. No derived format constant (`MAX_WINDOW_BYTES`, the chain-hash parameters) is invented outside Task 0.

### Verification

| Command                                                                  | Evidence                                                                                                    |
| ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------- |
| `cargo fmt --manifest-path packages/backend/Cargo.toml --all --check`    | Clean                                                                                                       |
| `cargo clippy --workspace --tests -- -D warnings`                        | Clean                                                                                                       |
| `cargo test -p kinhive-protocol`                                         | Crate tests, including `admit_coverage_*`, `window_renew_is_position_zero` and the Task 0 scope/epoch tests |
| `pnpm test:backend`                                                      | `space_control_plane.rs` and the extended `blob_auth_security.rs` are green                                 |
| `node scripts/check-invariants.mjs --write` then `pnpm check:spec-links` | Index fresh, every ID bound                                                                                 |
| `scripts/e2e-peers.sh run c2 --peers 51`                                 | Peak inside 128 MB; `permits` headroom recorded on #374                                                     |

---

## Owner answers (2026-12-10)

1. **Encoding constants (D8).** Confirmed as shipped: ids 16 B, keys and holders 32 B, signatures 64 B, `u64` seconds, domain tags `kinhive/owner-device/v1`, `kinhive/owned-window/v1` and `kinhive/window-extension/v1`, the 12-month maximum of 31 622 400 s, and the 16 MiB frame.
   - **Write scope replaced.** _Original owner text (2026-12-10):_ "A window carries at most 64 entries in at most 4096 encoded bytes, plus a fixed header and signature of at most 128 bytes." _Owner amendment (option (a), same day):_ the 4096-byte bound covers the scope's postcard encoding; the whole window is bounded by a computed `MAX_WINDOW_BYTES` (A.8). A plain entry is a canonical path prefix of at most 1024 bytes. A hashed entry is a depth (`u16`) plus a 32-byte chain hash `h_i = H(h_{i-1} ‖ len ‖ component_i)` over canonical components with `h_0` a fixed domain tag, required above 1024 bytes and allowed for any entry.
   - **Grant and line.** A grant is the user-facing object: a stable `grant_id`, an `epoch`, at most 64 lines, one expiry and one revocation; a line is a wire object carrying `grant_id` and `epoch`. Revoking a grant is one deny entry by `grant_id`; a verifier rejects a line whose epoch is older than the current one; every edit bumps the epoch; the line set renews atomically.
   - **Requests.** A request presents the window of the line covering the path it touches; a cross-line move presents at most two windows of the same grant and epoch.
   - **Plaintext paths** stay in the grant record; a window carries hashes only for hashed entries.
   - **Unblocks:** freezing `WIRE.md` at the mount.
   - _Canvas derivations, not owner words:_ the whole-Space depth-0 entry, `MAX_WINDOW_BYTES`, the chain-hash parameters, one line per grant in 3b and the amendment's own PR are recorded in A.8 and Task 0.

2. **Idle-timeout strike and timeout reset.** Answered (a). Demand-scoped connections: a client opens a connection, performs its exchange and closes it; the server holds no keepalive request and no server-initiated subscription in rung 3b. An idle connection collects one strike per read deadline and closes at the strike limit. Rung-3a Q1 and Q2 are answered (a) for this scope: an idle timeout counts a strike, and a dropped read future lets the stream finish and counts the strike. `read_deadline = 10 s` and `strike_limit = 6` are final. A future server-initiated subscription reopens the idle rule; it is out of scope here.

3. **Device-certificate signer.** Answered: `K`.
   - _Reading:_ the certificate is signed by `K`, as `WIRE.md` says; `root_i` certifies only `K` and never signs a peer's wire (R8 reading rule 3, § 14.1). The local QR/USB ceremony remains a physical-presence requirement, not a change of signer. R8 P-CAP-35's "root" means the chain top, not `root_i`; the note is added there.

These answers close the 3A Canvas Open questions 1, 2, 3 and 5 for rung 3b; Q4 is discharged by § A.6.
