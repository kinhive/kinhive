# Analysis: Rung 3a rework — control/byte planes and the two capability artefacts

| Field      | Value                                                                                                                                            |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| ID         | GH-374-20261127                                                                                                                                  |
| Date       | 2026-11-27                                                                                                                                       |
| Type       | Analysis — design record only (docs, no code, no `specs/` rules, nothing compiles)                                                               |
| Title      | Rung 3a rework — control/byte planes and the two capability artefacts                                                                            |
| Status     | Active — a draft for owner review, not a settled spec                                                                                            |
| Stacked on | R8 (`GGQPA-XXX-202610300057`), the frozen-Space record (#539), the successor re-publication record (#571), and the idea layer (#527, #556, #562) |

## Status

- State: Active
- Readiness: Needs the three owner answers in § 7 before a Canvas; the recommendation is § 8.
- Source: #374, reworked after the closed rung-3a PR and its staleness review.
- Resources: none

**Evidence base.** Unless a sentence says otherwise, `file:line` citations name `origin/main` at `32adb85be79d212b874b55b694a1b5342c8b85fa`. The checked-out staleness base was the earlier `0f833603d0da135f12ec0e54f32024138d3fa17f`; the protocol, backend, script, spec, idea and GH-374 Canvas paths cited here are unchanged between those two revisions. The closed PR is evidence only for what was proposed there, never for what exists on `main`.

This document is non-normative. It edits no behaviour, mints no spec ID, and does not make the closed PR's `AUTH-044` real. Its job is to make the next rung-3a Canvas small enough to implement without re-litigating the plane split.

## 1. Scope

### 1.1 What exists on `main`

The protocol crate already exists as a workspace member (`Cargo.toml:1-5`) with the licence, `publish = false`, `iroh`/`irpc`/`postcard`/`serde` dependency skeleton (`packages/protocol/Cargo.toml:1-13`). Its code surface is still only the identity module: `lib.rs` exports `id` and re-exports `SpaceCapability`, `SpaceId` and `SpaceIdParseError` (`packages/protocol/src/lib.rs:8-10`). `SpaceId` is the stable 32-byte type (`packages/protocol/src/id.rs:8-15`); `SpaceCapability` is still only `Read` or `Write` (`packages/protocol/src/id.rs:80-85`). The backend already re-exports those protocol types (`packages/backend/src/domain/space.rs:15`).

`packages/protocol/WIRE.md` is still marked a rung-2 stub (`packages/protocol/WIRE.md:1-4`), but it already carries the three profile names: CORE as the ciphertext plane, OWNED as authority over a mutable Space, and FROZEN as publication once with no heads, terms, epochs, deny list or purge (`packages/protocol/WIRE.md:7-13`). It also already carries `/kinhive/space/0`, the `/kinhive/space/1` freeze cut, `irpc` framing and FRAME-1 (`packages/protocol/WIRE.md:17-27`). No Space protocol is mounted in the backend router: the builder accepts blobs, gossip, docs and the two transitional hand-rolled ALPNs, then spawns (`packages/backend/src/startup.rs:236-258`). `AuthHook` manages only the docs, blobs and gossip ALPNs (`packages/backend/src/auth.rs:41-42`).

The GH-374 Canvas on `main` still describes rung 3 as one unit: capability type and verifier, Space ALPN session, blob gate in shadow, and wire/spec text (`spdd/prompt/GH-374-202611111117-[Feat]-protocol-crate-and-space-alpn.md:248-318`). The 3a/3b split was introduced only in the closed PR's edit to that Canvas; it is not a `main` fact. Reworking from `main` therefore means restating the split rather than pretending the closed edit landed.

### 1.2 What rung 3a is now

Rung 3a should be the **plane-correct, artefact-aware but still request-variant-independent foundation**:

1. A rewrite of `WIRE.md` that scopes the proof rule to control-plane streams and states the byte plane as hash-addressed ciphertext with no capability on the wire.
2. `BoundedBytes`/`BoundedVec`-style deserializer hardening, salvaged as mechanism rather than as part of the closed capability shape.
3. The FRAME-1/ALPN/error-code/strike-budget skeleton, with the accept-loop invariant of § 4 made part of the design before code.
4. Pure, testable models and verification logic for the two artefacts in § 3: the owned capability window and the frozen receipt. These are control-plane objects, not a universal `Capability`.
5. Loopback tests of framing, misuse budgets and artefact verification that do not mount a production router.
6. Small corrections already shown to be right independent of the protocol model: the `SpaceId` spec wording, protocol-test ownership in the invariant tooling, the spec-owner path coverage, and the portable awk regex.

Rung 3a should not implement a store-backed universal verifier, should not forward capabilities to the blob path, and should not burn positional request discriminants for concrete control operations. It also should not treat library-only framing as a production service: the first real router mount belongs with concrete requests in rung 3b.

### 1.3 What belongs to rung 3b

Rung 3b keeps the other half of the split, reshaped by the two planes:

1. Concrete control-plane request variants and their append-order policy: head subscription/quorum head read, grant-window renewal, key release, catalog, and later write submission. Manifest-log and key-service semantics still depend on later rungs; rung 3b must not smuggle them in merely because their messages exist.
2. Production router mounting, operational `AuthHook` wiring, connection lifecycle policy, and the real app-side stores/projections behind artefact verification.
3. The byte-plane authorisation migration: shadowing today's projected-grant gate, introducing the deny-list check where a provider holds heads, and only then making the new rule authoritative. Today's gate allows a fetch when the requester holds a projected grant for at least one share referencing the hash (`specs/authorization.md:53-63`; `packages/backend/src/blob_auth.rs:356-388`); R8 explicitly retires that hot-path projection query (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3335`).
4. Frozen-profile use of receipts, including coverage-exchange admission. The receipt format can be pure rung-3a work; using it as a live admission control is not.
5. Spec promotion and test binding for behaviour that actually lands. No spec ID is owed to rung 3a merely because the closed PR invented one.

## 2. Two planes

The controlling distinction is not “authenticated versus unauthenticated”. Both planes run over authenticated iroh peers. The distinction is what the bytes on that plane mean.

```mermaid
flowchart TB
  subgraph CONTROL["control plane - /kinhive/space/0"]
    H["heads and quorum reads"]
    G["owned windows, renewal"]
    K["key release"]
    W["write submission, catalog"]
    R["frozen receipt"]
    C["coverage exchange"]
  end
  subgraph BYTES["byte plane - iroh-blobs"]
    F["fetch ciphertext by hash"]
    P["encrypted manifest pages as blobs"]
    S["serving-side per-request decision"]
  end
  H -->|hash references, not artefacts| F
  H -->|hash references, not artefacts| P
  R -->|admission only| C
  F --> S
  P --> S
```

### 2.1 Control plane

The control plane is the Space ALPN session. R8's component list is subscribe, head and page fetch, key release, write submission and catalog (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:900-905`). In plane terms those are control operations and metadata exchanges; the encrypted page bytes themselves are fetched as ciphertext blobs, as both the Fetch right and the frozen artefact record state (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:490`, `spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:87-90`). Owned heads are signed by devices certified up to `K`; `K` is the chain top for grants and heads (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3216-3218`). This is where capabilities belong: they authorize operations that release keys, refresh authority, submit writes, admit a receipt holder to coverage metadata, or expose control metadata.

The control plane may require a proof in the first request message. That rule is safe precisely because it is scoped to `/kinhive/space/0` control streams. The current stub does not say this clearly: its CORE bullet already says “hash-is-capability”, while its FRAME-1 bullet says every stream carries authorization proof (`packages/protocol/WIRE.md:7-13`, `packages/protocol/WIRE.md:20-27`). Read as a universal rule over every stream in every profile, the two bullets contradict each other. Read as a rule over only the Space ALPN's control streams, they do not.

### 2.2 Byte plane

R8's invariant row is the byte-plane rule, verbatim:

> “**A fetch carries no capability, and the hash is the capability** (decided 2026-11-16, § 14.7). Authorisation is one test, the same for every provider shape: serve unless the requester's NodeId is on the deny list in the newest head the provider holds. Nothing else is checked — no grant, no projection, no cap on the wire.”

That is `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3289`. The longer rationale is explicit: a peer cannot derive a Space ciphertext hash without membership material; the remaining leak is old ciphertext after revocation, which the deny list handles only best-effort while epoch rotation protects new content (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3305-3327`). The same section accepts that a pure store node without a head serves under quota and rate limits alone (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3330-3333`).

The byte plane therefore carries ciphertext blobs and encrypted manifest pages addressed by hash. It has no capability verifier at all. Its serving-side decision is per request and local to the serving node: for an owned Space, consult the deny list in the newest held head when there is one; for a frozen Space, there is no deny list to consult, so the rule reduces to “serve if you hold the hash and your own policy allows” (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:179-185`).

### 2.3 What breaks if the planes are merged

1. **Frozen Spaces acquire the authority they deliberately abolished.** The frozen record says: “It is never presented on the bytes plane — a fetch carries no receipt, because the hash is the capability (§ 6).” (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:142`). Putting it there recreates a post-freeze verifier role and turns local serving policy into a central permission check that the frozen kind explicitly does not have (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:179-185`).
2. **A receipt becomes an access token instead of consent.** Frozen key material is bearer material after publication; holder binding does not survive on the wire because no verifier role remains (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:179-182`). Presenting a holder-named receipt to every provider leaks the holder identity and pretends access is still bound after the design says it is not.
3. **Owned revocation is overstated.** The deny list is a best-effort serving policy for old ciphertext; epoch rotation is the hard boundary for later content (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3313-3317`). A capability-checked byte plane would claim a hard per-request boundary that non-granter providers cannot actually maintain.
4. **Fetch/Serve availability collapses.** Pull-only holders and former holders can re-offer ciphertext; holding implies the right to re-offer (`idea/protocol.md:11-12`), and pull is an access level of its own (`idea/protocol.md:24-26`, `idea/read.md:15`). Requiring a live control-plane capability presentation for every byte transfer makes availability depend on the wrong object.
5. **Providers learn more, not less.** R6's final consequence is that the provider learns only that someone asked for a hash, strengthening the no-oracle boundary (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3332-3333`). A capability on the wire adds Space, rights, holder and freshness metadata to the hot path.
6. **The hot path becomes coupled to control-plane state.** R8 says the byte rule checks no grant, no projection and no capability (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3323-3327`). Reintroducing that coupling makes every store node depend on control-plane replication it may intentionally never run.

## 3. Two artefacts

The closed PR's single optional-expiry `Capability` fits neither artefact. The replacement is not a wider enum on the same shape; it is two objects with different lifetimes, signers and verifier inputs.

| Question                      | Owned capability window                                                            | Frozen receipt                                                                |
| ----------------------------- | ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| Space kind                    | owned only                                                                         | frozen only                                                                   |
| Plane                         | control plane                                                                      | holder-set control plane only                                                 |
| Signer / trust anchor         | certified owner device chain up to `K`                                             | `K` itself, no device chain                                                   |
| Holder binding                | holder NodeId must equal the TLS-authenticated peer                                | names a holder for consent/coverage, but post-freeze keys are bearer material |
| Lifetime                      | finite window; line may be perpetual or until a date                               | termless by type                                                              |
| Renewal                       | same line id, next cycle, automatic on owner contact and proactive near two thirds | none                                                                          |
| Revocation / deny list        | line closes; deny entry names line id and related ids                              | none exists                                                                   |
| Grants bytes?                 | no — bytes remain hash-is-capability                                               | no — bytes remain hash-is-capability                                          |
| Byte-plane artefact verifier? | no — only the deny-list/local serving decision                                     | no — only the local serving decision                                          |

### 3.1 The owned capability window

**What it carries.** Semantically — this analysis does not freeze a byte layout — the window carries a version and kind, the Space anchor, the issuer's device-certificate chain up to `K`, the holder NodeId, rights, a path scope only for write-side operations including tombstones, a not-before/expiry interval, a capability id and the issuer signature. That inventory starts from R8's pre-windowing field list, read with its R8 supersessions: no delegated mint chain and no optional expiry (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:950-968`). Every window also carries its stable line id, cycle number and optional predecessor link. The renewal policy is a property of the grant line, while the window itself is always finite (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1711-1715`).

Renewal issues the next window in the same line. Any authenticated owner contact can renew it, and the owner also renews proactively once two thirds of a window has elapsed; extension after dormancy is different and carries the expired cycle, a holder-signed nonce and a `resumed` marker (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1717-1721`). The default maximum window is three months, configurable between seven days and twelve months and never above the twelve-month protocol maximum (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1715`). P-CAP-24/25 state the invariant form: no capability is issued without expiry, and renewal issues a new window in the same line (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:473-475`).

The owner-minted rights vocabulary is not today's two-value enum. Fetch pulls ciphertext blobs and encrypted pages and implies Serve; Read implies Fetch and receives keys; Write is separately granted and is minted together with Read; Discover is catalog visibility. Store is different in kind because a provider mints it over its own disk, so it is not a Space-owner window right and needs no rung-3a artefact (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:488-497`). Fetch remains meaningful even though it is never presented on a byte fetch: it is the control-plane right that lets a holder learn the heads, catalog entries and content hashes from which ciphertext can then be fetched by hash. The idea layer is sharper still: a writer is also a reader (`idea/write.md:11-12`), while write is given directly to the peer it names and is never passed on (`idea/write.md:36-37`). `Mint` is removed; a holder never binds authority for a third party (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3242-3250`).

**What verifies it.** Verification is a control-plane operation. The surviving pieces of the pre-windowing checklist are holder equality with the TLS-authenticated NodeId, rights/scope sufficiency, expiry with stated clock-skew allowance, and deny-list inspection; the superseded parts are delegated minting, the old root chain top, and any provider-side capability check for Fetch/Serve bytes (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:952`, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:970-978`, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3289`). In the windowing shape the verifier checks the signature chain up to `K`, the line/cycle shape, and whether the line id, capability id or relevant ancestor id is denied (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1721-1725`, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:477-478`). “Offline” means no contact with the issuing device is needed; it does not mean state-free. Expiry and the deny list are inputs.

**What it does not grant.** It does not grant bytes on the byte plane, does not delegate minting, does not make write write-only blind authority, and does not itself release keys. Key release is a separate role-bound control operation (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:468-479`). A perpetual line still never produces a perpetual token: expiry is mandatory on every window (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1710-1715`).

**Does a verifier exist on the byte plane?** No artefact verifier does. The byte plane never parses this artefact; the serving node only makes its deny-list/local-policy decision. This is the central correction to the closed PR: the window authorizes control operations, while the hash authorizes a byte fetch in the narrow arithmetic sense of R6.

### 3.2 The frozen receipt

First keep the envelope and receipt apart. The frozen envelope is the publication artefact `{space: K, kind: frozen, root: R, issued_at, signature}` signed by `K`; the root covers encrypted pages, and blobs are content-addressed ciphertext (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:83-99`). The receipt is not the envelope and not a smaller owned capability. It is a per-holder control-plane object bound to the publication `(K, R)`.

**What it carries.** The proposed fields are `version`, `space` (`K`), `root` (`R`), `holder`, `rights`, `receipt_id`, `issued_at`, and a signature by `K`; Fetch is always present and Read appears when key material was released to that holder (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:121-134`). Its termlessness is structural: no expiry, no window, no renewal policy and no line id (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:134`). It carries no issuer chain or device certificate (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:83-85`).

**What verifies it.** Verification is offline against `K`: signature, `(K, R)` binding, and nothing else — no expiry, deny list, window, grant log or freshness (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:136`). The verifier's legitimate use is rare and control-plane-scoped: admission to the coverage exchange and possibly proof of membership in the declared holder set (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:142`, `spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:203-217`).

**Signing rule.** `K` signs the whole receipt at publication, with no device certificate or issuer chain. Because the receipt binds `(K, R)`, a second frozen bundle under the same `K` is a different publication, never a new version of the first (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:113-115`). Initial holder-set delivery is the last grant-shaped event the frozen Space has (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:148`). A latecomer receives a receipt only if `K` still survives to sign one; even then, that signature cannot make the receipt a byte-plane permission (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:152`).

**What it does not grant.** It does not grant write, because a frozen Space never changes (`idea/write.md:7`). It does not grant bytes: bytes and manifest keys are bearer artefacts after publication, and the receipt binds consent rather than access (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:179-182`). A late bearer holder can hold, read and serve without a receipt, but does not enter the receipt-gated coverage exchange (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:152-156`). The receipt therefore does not prove that the presenter is the original holder in any way the byte plane could enforce.

**Bearer hand-over.** After the initial holder-set issuance, ciphertext and manifest-key material move as bearer hand-overs: possession is enough to fetch or serve ciphertext, and possession plus the manifest key is enough to read (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:179-182`). Such a hand-over does not mint a new receipt and does not need one, because there is no post-freeze authority left to mint it (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:152-156`).

The exact line that disqualifies the closed shape is worth quoting:

> “A frozen receipt is not an entitlement — there is no deadline for a sweep to enforce and no revocation to cascade — so it lands as a different object kind, not as an entitlement with `expiry = null`; storing the latter would import the lifecycle matrix the decision removed.”

That is `spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:148`. The same sentence also disqualifies “one universal `Capability` with nullable expiry”: optional expiry is still the owned lifecycle shape, not a frozen object.

**Does a verifier exist on the byte plane?** No artefact verifier does. There is no frozen deny list, no membership-control service, and no receipt check on fetch. Serving is local self-defence: quota, rate limits or a local refusal (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:183-185`).

## 4. The accept loop

The closed PR's loop acquired a shared frame permit before `read_request_raw`, then read without a timeout whenever at least one handler was active. In that state a quiet connection could wait indefinitely for another stream while retaining a global permit; enough quiet connections exhaust the semaphore and starve unrelated peers. The permit was correctly dropped before spawning a long-lived handler, but only after the unbounded wait had already occurred (the closed PR's `space.rs`, lines 317-365 in that branch; the file does not exist on `main`, whose protocol crate exports only `id` at `packages/protocol/src/lib.rs:8-10`).

**Invariant for a correct loop.** A connection that is merely waiting for peer input must never hold a shared frame-allocation permit. A permit may cover only bounded work: reading a frame whose size is already known, decoding it, and performing the authorization decision. No handler effect or response byte may precede that decision, and the permit must be released before spawning a long-lived handler or entering any wait whose duration the peer controls.

_Relaxed by the owner's answer in § 9 (2026-11-29): with `irpc` kept, the permit may be held across a peer-controlled wait only under a deadline that does not depend on `active_handlers`._

**Mechanism (only with a phase-exposed reader).** Split the phases instead of wrapping all of `read_request_raw` in one permit; § 9 keeps `irpc`, so the fallback applies: one permit per request, bounded by a deadline, with a strike and a stream reset on timeout.

1. Wait for a new stream with no frame permit held.
2. Read the small length prefix with a fixed tiny buffer and a finite timeout, still without a frame permit.
3. Reject malformed or oversize prefixes before allocation, then acquire the shared permit immediately before allocating the declared frame body.
4. Read the body under a finite deadline, decode it, and make the control-plane authorization decision while the permit is held.
5. Release the permit before spawning any streaming or otherwise long-lived handler.
6. Bound header waits, body reads and decode/authorization independently of whether other handlers are active; active streams may keep the connection alive, but they must never licence an unbounded permit hold for a future request.

At `N` shared permits the large-frame memory bound remains `N × 16 MiB`, plus separately bounded header and stream state; `irpc`'s maximum frame is 16 MiB (`spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md:101-102`, `spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md:136`). Malformed or oversize frames, authorization failures and decode failures need separate strike accounting: decode failures sit on the larger budget so that FRAME-1's unknown-discriminant tolerance survives (`spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md:326`).

The phase split is not an implementation detail. The module analysis already records that `irpc 1.0` decodes a full request before application authorization, that `read_request_frame` allocates after checking only `MAX_MESSAGE_SIZE`, and that the handler exposes no size setter (`spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md:133-137`). If `read_request_raw` also hides stream acceptance inside the same opaque operation, moving the existing semaphore a few lines earlier or later cannot satisfy the invariant. A timeout-only patch can bound starvation, but it still holds a frame permit while waiting and may drop a partial frame; it is a mitigation, not the invariant.

A correct implementation therefore needs either an upstream or forked `irpc` reader that exposes accept/header/body phases, or a minimal wire-compatible reader for the documented varint-length-plus-postcard frame layout. The second option is not a new wire format, but it is a falsification of the closed PR's “`irpc` plus an external semaphore” implementation strategy. The earlier `irpc` recommendation already named the memory exposure and hand-rolled-header escape hatch (`spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md:151-156`); the rung-3a spike must settle this before any production ALPN is mounted.

The fixed-length header read still consumes a stream slot and a small buffer, so connection/stream concurrency limits and finite header deadlines remain necessary. They are separate budgets; they simply must not consume one of the large frame permits.

The rung-3a loopback tests should include the starvation case directly: fill the nominal permit count with quiet connections that each have one long-lived active handler, then prove a further valid request still obtains a permit and completes. A second test should prove every wait class has a deadline that does not depend on `active_handlers == 0`.

## 5. Salvage list

| Closed-PR item                                      | Verdict                           | What it becomes in the rebuild                                                                                                                                                                                                                                                                                                                              |
| --------------------------------------------------- | --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bounded.rs`                                        | salvage                           | Model-independent inner-allocation hardening. It remains necessary because `irpc` decodes a bounded outer frame before application authorization, but it is not a substitute for the frame permit or the § 4 invariant.                                                                                                                                     |
| FRAME-1/ALPN skeleton                               | salvage with rewritten scope      | Append-only discriminants, unknown-discriminant tolerance, `/kinhive/space/0` pre-release and `/kinhive/space/1` at the freeze cut, split strike budgets and error codes at `16+`. The proof sentence is explicitly control-plane-scoped; no byte-plane stream carries a capability. The stale cancellation-marker wording is not carried forward.          |
| Protocol-test ownership in invariant tooling        | salvage as a tooling prerequisite | `check-invariants.mjs` still treats only backend tests, JS test suffixes and `tests.rs` as test files (`scripts/check-invariants.mjs:211-217`). Add `packages/protocol/tests/` so generated invariant rows cite real test functions. `check-spec-links.sh` already scans that directory when present (`scripts/check-spec-links.sh:27-53`).                 |
| `spec-owner` coverage                               | salvage beside it                 | `spec-owner.mjs` still classifies only backend/web source, backend tests and e2e (`scripts/spec-owner.mjs:26-33`). The commit-msg gate already knows protocol paths (`scripts/hooks/commitmsg-spdd-instruction-gate.sh:37-40`, `scripts/hooks/commitmsg-spdd-instruction-gate.sh:115`), so spec ownership should catch up rather than leaving a split view. |
| `SpaceId` spec correction                           | salvage                           | The spec still says `NamespaceId` at the three identity spots (`specs/space-identity.md:11-25`) while code already re-exports protocol `SpaceId` (`packages/backend/src/domain/space.rs:15`). Correcting the spec is a docs alignment, not a protocol decision.                                                                                             |
| Portable awk regex                                  | salvage, separately               | `ID_BODY` still uses the `{2,4}` interval (`scripts/check-spec-ids.sh:43-48`) even though the scanner already works around missing word-boundary support (`scripts/check-spec-ids.sh:105-133`). The expansion is useful for older awk implementations, but it is a lightweight tooling fix and needs its own dated waiver when implemented.                 |
| `Capability`, `Verified`, `StoreCapabilityVerifier` | do not salvage                    | The single kind-plus-optional-expiry object fits neither artefact in § 3, and a projected-grant verifier is the byte-plane model R8 retired. Replace them with separate owned-window and frozen-receipt parsers/verifiers.                                                                                                                                  |
| Universal capability envelope                       | do not salvage                    | It is the plane merge rejected in § 2. Control-plane dispatch may still have one authorization funnel, but that funnel dispatches artefact type plus operation and never runs on iroh-blobs streams.                                                                                                                                                        |
| `MintPolicy`                                        | drop                              | `Mint` is removed, including write delegation (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3242-3250`; `idea/write.md:36-37`). There is no policy trait to preserve “just in case”.                                                                                                                                        |
| Session-capability blob cache                       | drop                              | It exists only to carry a capability from the Space ALPN to the blob ALPN. That is the prohibited plane merge; byte-plane authorization is deny-list/local-policy per request instead.                                                                                                                                                                      |
| Closed accept loop                                  | do not salvage                    | Keep the strike/semaphore motivation, not the loop. The rebuilt loop must satisfy § 4 before concrete request variants are added.                                                                                                                                                                                                                           |

## 6. `AUTH-044`

`AUTH-044` has no owner on `main`: it is absent from `specs/`, `specs/invariants.md`, `packages/` and `scripts/`. The authorization spec moves from “Defence-in-Depth Layers” directly to “Directional Trust Model” with no Space-protocol capability-gate section between them (`specs/authorization.md:306-318`). Nothing needs to be retired from the living spec because nothing landed.

The closed PR's `AUTH-044` should nevertheless be treated as dropped as a requirement. Its text made one rule cover both “no control-plane payload before proof” and “no blob byte before proof”; the second half is false under R6. Reusing the same identifier for a narrower rule would not violate the append-only ledger technically — the ID never entered `main` — but it would import the closed semantic baggage into review conversation. New IDs should be minted only when the implementation changes `specs/`:

- control-plane proof enforcement, if it lands, belongs to `specs/authorization.md` under a section that names the Space control plane;
- byte-plane authorization belongs to `specs/authorization.md` § “Blob-Level Authorization”, by amending or superseding the current projected-grant statements there (`specs/authorization.md:49-63`);
- `specs/invariants.md` is regenerated from real statements and real bound tests, never hand-filled from a closed branch.

The generated row in the closed PR also showed why protocol-test ownership matters: helper functions and whole files were credited as bound tests. The generator must see `packages/protocol/tests/` before any new row is generated, or the same defect returns with a new number.

## 7. Owner questions

_Questions 1–3 are answered in § 9._

1. Should the strict quiet-connection permit invariant be treated as falsifying an unmodified `irpc` `read_request_raw` accept loop, making a phase-exposed or wire-compatible frame reader the rung-3a spike target? (yes/no; recommendation: yes)
2. Should the owned window encode the full owner-minted rights vocabulary from the start — Discover/Fetch/Read/Write, with Write issued together with Read/Fetch and Store staying provider-local — or only the rights the first concrete operations use? (full vocabulary/operational subset; recommendation: full vocabulary, unused rights rejected at dispatch)
3. Should byte-plane authorization migration stay in rung 3b only as shadow work until signed heads exist, with authoritative cutover after the head chain lands? (yes/no; recommendation: yes)

## 8. Recommendation

Rework fresh from `main`; do not rebase the closed PR. Land the independent tooling corrections first, then rebuild rung 3a as a library-only, plane-correct foundation: rewritten wire text, bounded deserializers, separate owned-window and frozen-receipt artefacts, and an accept loop whose permit invariant is tested before concrete request variants exist. For framing, prefer a phase-exposed upstream/forked `irpc` reader if one is feasible; use a wire-compatible local frame reader only if the spike shows that the phase boundary cannot be had otherwise. Keep production mounting, concrete control messages, receipt admission and byte-plane migration in rung 3b or their later owning rungs.

The strongest counter-argument is not merely that the closed PR is faster to salvage. It is that the strict permit invariant may overcorrect the bug: `irpc` was chosen because streaming cancellation and error semantics are subtle (`spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md:141-155`), while a fair semaphore plus a finite timeout independent of active handlers could bound memory without forking or reimplementing any framing. That path carries less implementation risk today.

The counter-argument is real, and it is exactly what owner question 1 must settle. It still does not make the closed loop satisfy the stated invariant: a permit remains held while the peer controls whether input arrives, and timeout cancellation can intersect a partial frame. Since no production Space ALPN is mounted on `main` (`packages/backend/src/startup.rs:236-258`), the cheapest time to measure the phase-exposed reader is before the first interoperable peer exists. If the spike shows that phase exposure is impractical, the owner should consciously relax the invariant and document the weaker bounded-wait guarantee rather than pretending the `read_request_raw` loop satisfies the stronger one.

## 9. Owner answers

Answered by the owner (baterja) on 2026-11-29 and 2026-11-30.

**Question 1 — answered: no fork and no local frame reader.** The `irpc` limitation is judged survivable: the frame cap already bounds a single allocation, and the maintainers know server-side admission control is missing — [n0-computer/irpc#93](https://github.com/n0-computer/irpc/issues/93) is open, and #28 introduced the 16 MiB cap in place of unbounded preallocation. Rung 3a therefore keeps `irpc` plus the external semaphore.

Consequences, recorded so the rebuilt loop is not measured against a rule it cannot meet:

- § 4's invariant is relaxed from "never while waiting" to: **a frame permit may be held across a peer-controlled wait only under a deadline that does not depend on `active_handlers`; a timeout must release the permit, reset the stream and count a strike.** The permit still covers the request read, the decode and the authorization decision, and it is still released before any long-lived handler.
- The starvation test changes accordingly: quiet connections may delay a valid request by at most one header/body deadline, never indefinitely. The loopback test asserts completion inside that bound instead of immediate admission.
- The exposure stays `permits × 16 MiB`, and a quiet connection also holds one permit for up to the deadline. `permits` is sized against that product, and the fair queue is what keeps a legitimate peer from waiting behind every quiet one.

**Question 2 — answered: the full vocabulary (option A), on 2026-11-30 — then narrowed the same day.** The owned window encodes Fetch/Read/Write from the start; a right that no implemented operation consumes is refused at dispatch instead of silently accepted, and `Store` stays provider-local. Discover was withdrawn from the owner-minted vocabulary after the analysis in `spdd/analysis/GH-374-20261130-[Analysis]-discover-and-frozen.md` (§ 7): catalog visibility is the serving node's policy, an owned Space is listed only by the owner's own nodes, and a holder does not list an owned Space it does not own. The frozen receipt is the other artefact: it may carry only Fetch, plus Read when key material was released; anything outside that set is rejected when a receipt is verified or published.

**Question 3 — answered: yes, on 2026-11-30.** The byte-plane gate stays shadow work in rung 3b until signed heads exist: the new rule runs beside the projected-grant gate, records disagreements and blocks nothing, and the cutover becomes authoritative only after the head chain lands. Before signed heads, "the newest head" is not anyone's attested state, so enforcing would mean trusting an unsigned head or adding the central checker R8 rejects. The shadow must carry a written definition of what counts as a disagreement, where it is recorded, and the cutover criterion (bound tests with no unexplained denial, or a stated window), or it becomes permanent by inertia. Serving must also stay independent of control-plane liveness throughout: a fail-closed early cutover would break access for holders without a fresh head.

**The derived sentence — confirmed as option A, on 2026-11-30.** `idea/read.md:16` loses its `derived — needs owner confirmation` marker: the same ordered history yields the same official state, and a deterministic read becomes part of rung-4 acceptance. Two scoping rules belong to the claim rather than being exceptions to it: "state" means the official state — manifest, names, tombstones, heads — never what a node materialised, because selective sync is local policy (`.kinhive-select`); and "the same history" means the same **ordered** history, because the model is owner-ordered, not CRDT. Byte availability is not part of state. If rung 4 finds an official-state divergence that these rules do not explain, the claim is revised with the input named, not weakened in advance.

## 10. Upstream option — recorded, not filed

The phase-boundary gap is real but was not filed, by the owner's decision of 2026-11-29. It is kept here as a future option; revisit if a production Space ALPN is mounted on a public endpoint, or if `irpc` ships an admission hook.

Draft, unchanged and not posted:

> **Title:** Expose accept/header/body phases, or a caller-provided max frame size, for server-side admission control
>
> `read_request_raw` / `read_request_frame` accept the stream, read the length prefix and allocate the body in one opaque call (`src/rpc.rs:1798-1912`). `MAX_MESSAGE_SIZE` is a 16 MiB const with no per-service override (`src/rpc.rs:149`).
>
> For a public server this leaves two options: hold a global allocation permit across the whole read — including the time the peer controls whether bytes arrive, which turns quiet connections into a starvation vector — or reimplement the frame reader. Neither is what a caller wants.
>
> Ask: either expose the phases (`accept_bi` → read size → hand back), or accept a caller-provided `max_message_size` / allocation hook. The second is enough to build admission control without forking. Per-connection serialization already bounds the default case; this is about bounding memory across connections.
>
> Related: #93, #28 (origin of the 16 MiB cap).
