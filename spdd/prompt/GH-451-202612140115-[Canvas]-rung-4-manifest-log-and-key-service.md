# REASONS Canvas — Story #451 rung 4: the manifest log and the key service

| Field      | Value                                                                                                                                                                                                                                |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Canvas ID  | GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service                                                                                                                                                                     |
| Story      | #451                                                                                                                                                                                                                                 |
| Status     | Draft — all 13 open questions answered (Owner answers 2026-12-17); for owner review before implementation                                                                                                                            |
| Analysis   | `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`, `spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md`, `spdd/analysis/GGQPA-XXX-20261214-[Analysis]-idea-conformance-map.md` |
| Norms      | `spdd/template/backend-norms.md`                                                                                                                                                                                                     |
| Safeguards | `spdd/template/global-safeguards.md`                                                                                                                                                                                                 |

This Canvas specifies rung 4 of the protocol migration (MS § B.6, `:315`; R5 Phase 3 in R8 § 6.13): the manifest log and the key service, behind a per-Space engine flag. It is the gate of increment I1 in the conformance map (MAP `:164`) and the owner of the rung-4 deferrals in the `O` section of 3B (`:430`) and in its deferred-operations table (`:119-124`). The Canvas is normative for the rung-4 implementation, not for today's code: current behaviour is cited as evidence that a gap exists, and the rung is the target.

**Path convention.** Every citation was checked at `5afc9d8e` (origin/main), except 3B, which is cited as edited by this Canvas's own one-sentence pointer (its lines after `:124` move by two). Paths are repo-relative. Short labels:

- **R8** = `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`
- **MS** = `spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md`
- **MAP** = `spdd/analysis/GGQPA-XXX-20261214-[Analysis]-idea-conformance-map.md`
- **3B** = `spdd/prompt/GH-374-202612090145-[Canvas]-rung-3b-production-mount.md`
- **WIRE** = `packages/protocol/WIRE.md`

Two words collide in the record and are kept apart here:

- **Grant epoch** — the `epoch` field of an owned window (WIRE `:122`), bumped by a grant edit. Rung 4 never bumps it (§ O).
- **Key epoch** — the epoch of the Space's manifest encryption key, carried by every signed head (R8 `:1027`, `:1060`). Read revocation and scheduled rotation advance it (R8 `:1207-1213`, `:1223`).

**Owned Spaces only.** Every Space in this Canvas is an owned Space. A frozen Space has no owner, no head chain, no terms, epochs, deny list or purge (WIRE `:26-28`), so nothing in A.2–A.7 applies to it; the frozen kind is its own later increment.

---

## R — Requirement

Rung 4 gives an owned v2 Space its state as an end-to-end-encrypted, owner-sequenced manifest log served over `/kinhive/space/0` and the byte plane, and builds the key service that releases the manifest key only to Read holders. A v1 Space stays on `iroh-docs` unchanged.

The rung is complete when:

1. **Engine flag.** A Space is born v1 or v2 and keeps its engine; an owned v2 Space creates no `iroh-docs` document, its `SpaceId` is a random `K`, and its invite carries no `DocTicket` (A.1).
2. **Manifest log.** The owner's node sequences every change of an owned v2 Space into a signed head over a paged, Merkle-rooted, encrypted snapshot; pages are blobs on the byte plane (A.2).
3. **History retention.** The log ships with the retention rule in A.3: what is kept, for how long, and who prunes it.
4. **Key service.** Key epochs, the Space secret, K1 release by an owner device in standing (Owner answers 3 and 3a), rotation on Read revocation and the scheduled-rotation mechanism, and K2 envelopes as a per-Space option (A.4).
5. **Requests.** `Head` and `KeyRelease` are appended to `SpaceRequest` after `WindowRenew`; nothing is renumbered (A.5).
6. **Holder path.** A holder reads heads by quorum, accepts the highest valid `(term, seq)`, halts on equivocation, fetches changed pages, decrypts them, and feeds the reconciler a snapshot diff instead of docs entries (A.6).
7. **Two copies.** File hashes are content references, not GC roots; a node with serving off releases its store copy after a verified destination write, and a node with serving on keeps and serves it (A.7).
8. **No plaintext to a non-reader.** A per-role wire leak test proves that a Fetch-only holder receives heads, pages and ciphertext and no key material, and that a revoked reader cannot decrypt a page sequenced after the rotation (A.8).
9. **Parity.** Story 70 convergence and the 3 s latency baseline hold on owned v2 Spaces, or R8 trigger 1 fires (A.8).
10. **Spec.** The sections named in A.9 carry the rung's statements, minted when the implementation lands and each bound to a named test.

---

## E — Existing Context

### What rungs 1–3b shipped (prerequisites, not tasks)

- **The protocol crate.** `packages/protocol` with `accept`, `bounded`, `frozen`, `id`, `owned`, `request`, `rights` and `wire`; licence `MIT OR Apache-2.0`, `publish = false` (MS `:276`).
- **One request.** `SpaceRequest::WindowRenew` at position 0, carrying its `Proof` first (`packages/protocol/src/request.rs:34-43`); the module header records that head subscription, key release and write submission are deliberately absent (`packages/protocol/src/request.rs:8-10`). WIRE's request table has the one row (WIRE `:53-57`).
- **Admission.** One accept loop per connection, shared permits, two budgets, and demand-scoped control connections with no server-initiated subscription (WIRE `:59-69`). `Dispatch::required_right` sees only the operation (`packages/protocol/src/accept.rs:104`); the backend maps `WindowRenew` to `Fetch` only on an issuing node (`packages/backend/src/protocol/space.rs:120-130`).
- **Artefacts.** The device certificate signed by `K` (WIRE `:89-102`) and the owned window with `grant_id`, grant epoch and the bounded write scope (WIRE `:104-133`); the verifier order, ending in the deny check and the grant-epoch check (WIRE `:131`). `DenyKey` and `DenyView` are at `packages/protocol/src/owned.rs:844` and `:856`; `verify_window` at `:918`.
- **Rights.** Fetch, Read, Write, with Read implying Fetch and Write implying Read (WIRE `:158-164`; `packages/protocol/src/rights.rs:13-21`).
- **Mount and gates.** `SPACE_ALPN` is in `AuthHook`'s managed list (`packages/backend/src/protocol/auth.rs:45-50`) and in the router (`packages/backend/src/startup.rs:274-297`); the deny snapshot and the shadow are wired beside the projected-grant gate (`packages/backend/src/startup.rs:242`, `:260-269`). The spec section is `specs/authorization.md` § "Space Control Plane" (`:319`), AUTH-044…AUTH-050.
- **iroh 1.7.0** pinned (#643); discovery settled (#645): no provider list, a signature is consent, no listing field in the frozen envelope.

### What the Space state path is today

- **Identity.** `SpaceId` is the `iroh-docs` `NamespaceId`, converted one to one (`packages/backend/src/doc_keys.rs:49-56`); a share is created from a docs namespace (`packages/backend/src/services/share_service/lifecycle.rs:98`).
- **Write material leaves the owner.** A Write invite shares the doc with `ShareMode::Write` (`packages/backend/src/services/share_service/invites.rs:125`), so the joiner holds the namespace secret (MAP `:35`).
- **No cipher.** No content cipher exists in the backend (MAP `:32`); blobs are stored and served as plaintext.
- **Reconciler input.** `IncomingManifestEntry { relative_path, content_hash, last_seen_revision }` (`packages/backend/src/reconciler/engine.rs:10-14`), built from docs entries in the mirror loop (`packages/backend/src/services/share_service/mirror_sync.rs:205-209`). The loop runs every 3 s (`packages/backend/src/config.rs:440`).
- **Blob gate.** `authorize_blob_access` allows when the peer holds a projected grant for any share referencing the hash (`packages/backend/src/protocol/blob_auth.rs:356-387`); the share index is rebuilt at startup (`packages/backend/src/services/share_service/sync_registration.rs:28`).
- **Reclaim.** Removal-only: `capture_space_hashes` reads one document (`packages/backend/src/services/blob_reclaim.rs:440`), and `document_hashes` unions every surviving document's hashes into the live set (`packages/backend/src/services/blob_reclaim.rs:490`). The module never touches a blob with no removal behind it (`packages/backend/src/services/blob_reclaim.rs:44-45`). The card body cites `document_hashes` at `:278`; it sits at `:490` on this tree.

### Gaps this rung closes

- No signed head, no page, no key epoch and no key release exists.
- No v2 engine: every Space is an `iroh-docs` namespace.
- No per-role leak test can be written: there is nothing encrypted and no Fetch-only holder (MAP `:62`, `:69`, `:85`).

### Anchored facts the design rests on

- **Manifest protocol.** Owner sequencing and the head fields (R8 `:1027`); the paged, Merkle-rooted snapshot whose entries hold the encrypted path, file metadata, the content hash list and the per-version content key, encrypted with the epoch key using deterministic SIV-style encryption (R8 `:1028-1034`); implicit deletes with tombstone metadata in the decrypted layer (R8 `:1036`); head acceptance and equivocation (R8 `:1037`); the two layers (R8 `:1042-1046`).
- **Key hierarchy.** Space secret, epoch key and content key `KDF(Space secret, plaintext hash)` (R8 `:1052-1061`); chunked AEAD with a fixed chunk size (R8 `:1063`); keyed-convergent dedup per Space (R8 `:1068`, `:3254-3268`); K1 and K2 (R8 `:1072-1076`).
- **Revocation.** Lazy Read revocation re-encrypts manifest pages only (R8 `:1207-1213`); purge is crypto-shredding (R8 `:1215-1221`); periodic rotation (R8 `:1223`).
- **Identity.** `K` is the chain top for grants and heads, and every "verifies up to the Space root" now means `K` (R8 `:3219`); `root_i` only certifies `K` and is not in this rung (MAP `:174`, I6).
- **Freshness.** Quorum head read of up to `T = 8` serving peers, highest `(term, seq)`, equivocation halts; with one known source nothing is claimed (R8 `:3276-3278`).
- **Byte plane.** "A fetch carries no capability, and the hash is the capability" (R8 `:3291`, R6); co-membership and NodeIds on the wire (R8 `:3295`, R10).
- **Growth laws.** The manifest-log row is **Open** and assigned to this decision (R8 `:2416`); the epoch-key-history row carries the open rotation rules (R8 `:2413`); the grant-log row (R8 `:2412`).

---

## A — Approach

### A.0 Settled decisions — encode it, do not re-open

> - "Serve is implied by Fetch, hence by Read, and serving is a **holder-side activation toggle** (P-CAP-14, R5 § 13)."
> - "The manifest log therefore records file hashes as **content references for verification**, not as GC roots; whether a node keeps the bytes is local policy, expressed by its serving toggle."
> - "`document_hashes` … is deleted with `iroh-docs` rather than fixed."
> - Rights vocabulary is **Fetch / Read / Write** only: `Serve` is retired (implied by Fetch), `Mint` is removed, `Discover` is withdrawn.
> - Discovery (#645): no provider list, a signature is consent, no listing field in the frozen envelope.
> - FRAME-1: a retired variant stays a reserved tag forever; request enums only append.

**Scope in (#451, restated; the service-layer Fetch-only grant level is re-homed here from #606):** manifest log (signed heads and encrypted pages, owner-sequenced, snapshot compaction with a checkpointed head chain, and the retention rule it ships with); key service (epoch keys, wrapping, release by an owner device in standing (P-CAP-19 as amended in R8 § 15), rotation on Read revocation P-CAP-07 and on schedule, K1/K2 envelope modes P-CAP-24…P-CAP-29); `Head` and `Page` request variants appended to the request enum (FRAME-1: a retired variant stays a reserved tag forever); owned v2 Spaces behind a flag with v1 staying on `iroh-docs`; the reconciler's input changing from docs entries to decrypted snapshot diffs; the two-copies behaviour above; a service-layer Fetch-only grant level for owned v2 Spaces (the offer flow and UI stay #606).

**Scope out (verbatim):** rung 5 (remove `iroh-docs`/`iroh-gossip`, migrate or archive v1 Spaces) and rung 6 (publication); W1 owner-sequenced writes and the retirement of `ShareMode::Write` (R5 Phase 4, its own story); storage pooling, Store contracts, quotas and possession audits (R5 Phase 6); re-share semantics (Story 79 / #193).

The `Page` variant is settled in Owner answers 5; the key-release rule (live-term holder and owner-device standing) in Owner answers 3 and 3a. No scope item carries an open question. Every other decision in A.1–A.9 is the Canvas's own; each names its rejected alternative.

### A.1 The v2 engine and its identity

- **Birth-time engine.** The engine is a property of the Space, fixed at creation and recorded in the Space's creation event. A node-level flag decides only whether `shareCreate` may create an owned v2 Space; it never converts an existing one, in line with "a Space is born owned or frozen; nothing converts in place" (WIRE `:30`). A v1 Space keeps every current path.
- **Identity.** An owned v2 Space's `K` is a fresh random Ed25519 key generated at creation; its public key is the `SpaceId` (R8 `:3209`). No `iroh-docs` namespace exists for it. `K`'s secret is held on the creating node in a local key store with the same at-rest protection as the node identity (`specs/endpoint-runtime.md` § "Node Identity Persistence"). Moving `K` under a seed-derived `root_i`, and the recovery kit, belong to #649.
- **Owner device and term.** The creating node is the Space's only owner device in rung 4. At creation, `K` issues the node's device certificate (the 3b artefact, WIRE `:89-102`) and a term certificate naming that device at term 1. Every head carries the term (R8 `:1137`). Handover, the sequencer lease and a second owner device are out of scope (§ O).
- **Invite and join.** A v2 invite carries `K`, the owner's address and the entitlement-claim token, and no `DocTicket` (R8 `:1334`). The claim delivers the cycle-0 window exactly as 3b does (3B `:137-141`); the joiner then reads a head, releases a key if its window carries Read, and fetches pages.
- **Write on v2.** An owned v2 Space accepts no Write grant in rung 4: W1 is scoped out, and an owned v2 Space has no document whose write secret could stand in for it. Only the owner's node changes an owned v2 Space. A Write invite for an owned v2 Space is refused with an explicit error; Write arrives with #648.
- **Fetch-only on v2.** The grant record gains a Fetch-only level for owned v2 Spaces, so the window service can mint `{Fetch}` windows (WIRE `:164`). It is reachable through the service layer and the tests; the offer flow and its HTTP/UI surface are #606.

**Alternative rejected:** an owned v2 Space that keeps an `iroh-docs` namespace for identity and only moves content to pages. It keeps the namespace secret as `K`'s signing material and the Write-mode export path the map calls the sharpest custody gap (MAP `:35`), and it would make rung 5 a second identity migration.

### A.2 The manifest log

**Sequencing.** The owner's node turns every local change of an owned v2 Space (the watcher's output, R8 `:1337`) into a new snapshot and signs the next head. A head is a signed artefact with its own domain tag, following the WIRE convention that each kind has its own tag (WIRE `:85`). Its body is `{version, space K, term, key epoch, seq, root, prev, timestamp, envelopes?}` plus the deny registers below (R8 `:1027`, `:426`). `envelopes` is absent when K2 is off and otherwise holds the hash of the envelope-set blob (A.4). `prev` is the hash of the previous head; `seq` increases by one per head; `root` is the snapshot's Merkle root.

**Snapshot and pages.**

- An entry holds the encrypted path, the file metadata, the ciphertext hash list and the per-version content key (R8 `:1028-1032`). An empty file is an entry with no blob, so v2 has no zero-byte sentinel (R8 `:1086`, MS `:187`).
- Entries are grouped into pages; the snapshot root is a Merkle root over the page hashes. A page that did not change keeps its ciphertext and hash within a key epoch, because pages use deterministic SIV-style encryption under the epoch key (R8 `:1034`).
- **Two layers in every page.** A page carries a plaintext storage section — the ciphertext hashes and sizes its entries reference — and the encrypted meaning section (paths, metadata, content keys). The storage section is what a Fetch holder needs to mirror bytes without a key (R8 `:1042-1046`); it reveals counts and sizes, which is the accepted residue (R8 `:1308-1312`).
- Pages and content blobs are byte-plane objects (WIRE `:16`). A holder learns page hashes from the root and fetches them by hash.
- Page size, the paging scheme and padding are measured by prototypes 2 and 5 and fixed on the protocol PR, not chosen here (Open question 2, answered (a)).

**Deny registers in the head.** The head carries the two registers R8 keeps apart (R8 `:429`): the revoked grant ids, so a third-party verifier refuses a revoked window on the control plane (R8 `:1198-1203`), and a projection the byte-plane gate checks per requester (R8 `:3327`). The second register carries a per-Space keyed hash of each denied NodeId, `H(tag, K, NodeId)`, so a provider hashes the requester and compares without any NodeId in clear (Owner answers 4; R8 `:3295`). The deny and K2 lookup hashes use distinct domain tags; because `K` is public, `H(tag, K, NodeId)` is a public salt, and the residue is the one accepted in Owner answers 4. Both registers prune on the 3b rule (3B `:199-200`, P-CAP-22).

**Head acceptance (holder and provider).** Verify the head's signature chain up to `K` (device certificate, term certificate, head signature); accept the highest valid `(term, seq)`, lexicographic, term first; reject a term lower than the highest seen (P-CAP-17); two heads with the same `(term, seq)` and different roots are equivocation: that Space's sync halts, the event is recorded and the user is alerted, and no winner is picked (R8 `:1037`, `:3276`).

**Compaction and the checkpointed chain.** Compaction is an owner action on the sequencer: it drops the page sets of every head older than a chosen checkpoint head and keeps the heads themselves. The chain stays verifiable because heads are never dropped, only the page sets they point to. A rotation (A.4) also starts a fresh page set, since every current page is re-encrypted.

**Alternative rejected:** a log of operations replayed by readers instead of snapshots. R8 chose snapshots so readers compare roots and fetch only changed pages (R8 `:1034`), and an operation log makes every reader re-run conflict-free application — the property W1 reserves for the sequencer.

### A.3 History retention — the rule this rung ships with

This closes the **Open** manifest-log row of R8 § 7.9 (`:2416`) for rung 4 and is #451's first acceptance criterion.

**The rule.**

1. **What is kept.**
   - **Every head**, for the life of the Space, on the sequencer: one fixed-shape record per change. Audit reads it (who sequenced what, under which term), and it is the equivocation evidence.
   - **Every page set reachable from a retained head**, on the sequencer: current and superseded entries, tombstones included. A tombstone keeps the removed entry's last version reference (content key and ciphertext hashes), so removal and written-empty stay different operations (R8 `:1151`), which is what Story 91's peer-side opt-out keys on (#205), and so undelete can restore the version.
   - **The bytes of superseded versions**, on the sequencer: its live set (A.7) includes the content references of every retained page set, because undelete restores bytes, not only metadata. A content reference is still not a GC root anywhere else: a holder keeps only what its own serving toggle says.
2. **For how long.** Until the owner prunes it. Nothing expires automatically in rung 4. Whether and when an automatic horizon runs is Owner answers 13: none in rung 4; compaction stays manual.
3. **Pruned by whom.** Only the sequencer, and only on an owner action: **compaction** to a checkpoint (drops page sets and the bytes only they reference; keeps every head) or **purge** (crypto-shredding: destroys the Space secret and every epoch key, P-CAP-23; local to the node and does not notify other peers, SPACE-007, R8 `:1215-1219`). A holder prunes its own disk by its own policy; nothing a holder does changes the sequencer's history.
4. **What a holder keeps.** Its newest accepted head per Space (plus any equivocation evidence) and the pages of that head. History pages are not shipped to holders: a reader is released the current key epoch only (A.4), so older-epoch history is readable on the owner's node alone.

**Growth law.** One head per sequenced change, plus the pages that change touched, within an epoch; a rotation adds one full page set. In rung 4 only the owner's own node writes an owned v2 Space (A.1), so no other actor can make the log grow: the Write-holder inflation vector R8 names (`:2416`) arrives with remote writes in #648, which must carry the per-writer quota (Owner answers 12). Ciphertext bytes on the sequencer grow with churn until the owner compacts; that cost is the price of undelete and is stated in the PR body.

**Anchors.** Undelete needs the superseded version's key and bytes (kept, item 1). Audit needs the ordered, signed record of changes (every head, item 1). Story 91 needs tombstones distinguishable from written-empty entries and the removed version reachable (item 1). None of the three needs a time bound to work; a bound only trades their reach for disk, which is the owner's call.

**Alternative rejected:** a fixed horizon now (for example the 90 days P-CAP-29 uses for windows). It would decide undelete's reach with a number no measurement or owner answer supports; the horizon stays a tunable above a rule that already works.

### A.4 The key service

**Keys held on the owner's node.**

- **Space secret** — generated at creation, never rotated (R8 `:3256`), held on the owner's node only. Rung 4 releases it to nobody: a reader gets content keys from decrypted entries (R8 `:1061`) and never needs the secret. This keeps the idea layer's open door closed in the narrowest way — whoever holds the secret is a reader, and it never reaches a peer asked only to keep bytes (`idea/backup.md:53`). Who else may hold it is a question #648 must answer, because a remote writer derives content keys from it (R8 `:1116`).
- **Key epochs** — one random symmetric key per epoch (R8 `:1060`). Epoch keys are retained while content sequenced under them exists (P-CAP-23) — under A.3, while a retained page set uses them.
- **Content keys** — `KDF(Space secret, plaintext hash)`, stored inside the encrypted entry (R8 `:1061`). Content is chunked AEAD with a fixed chunk size (R8 `:1063`); the chunk size is measured by prototype 5 and fixed on the protocol PR (Open question 2, answered (a)).
- Every key-service mutation (epoch created, rotated, envelope sealed, release served, purge) is an event on the owner's event store through `emit_strict`; secret bytes live in the key store, not in event payloads.

**K1 release (default, R8 `:1076`).** A Read holder sends `KeyRelease` with its window as proof. The node verifies the window (WIRE `:131`), requires `Read`, refuses a window whose issuing device is revoked or out of standing on its record, and returns the current key epoch's number and key over the authenticated session; the session's TLS binding to the holder is the binding R8 names (R8 `:1074`). It never returns an older epoch: rotation re-encrypts every current page (R8 `:1210`), so a reader needs only the current key. The device holding the live term is always in standing and releases; any other owner device releases only while in standing (Owner answers 3 and 3a).

**K2 envelopes (per-Space option, off by default, R8 `:1075-1076`).** For each Read holder and each key epoch, the owner's node seals the epoch key to the holder's endpoint key and publishes the envelope set as a blob whose hash is the head's optional `envelopes` field, so a holder catches up while the owner is offline. The sealing primitive is part of the library set confirmed in Owner answers 1; the lookup key that tells a holder which envelope is its own is the per-Space keyed hash of its NodeId (Owner answers 4), so no NodeId appears in clear.

**Rotation on Read revocation (P-CAP-07).** Every grant-removal path that removes a Read-or-stronger grant of an owned v2 Space appends, in the same `emit_strict` batch as the grant's deny entry (AUTH-050), a rotation: a new key epoch, every current page re-encrypted under it, and the next head carrying the new epoch and the updated deny registers (R8 `:1207-1213`). The revoked holder keeps what it could already decrypt and nothing sequenced after (R4, R8 `:3289`). Coalescing is settled in Owner answers 8 (one rotation per batch that removes at least one Read grant); skipping is settled in Owner answers 9: skip when the release record shows no K1 release and no sealed K2 envelope for the grant, once a test proves the release record complete; until then the provisional branch always rotates.

**Scheduled rotation (R8 `:1223`).** The mechanism ships: a per-Space interval in `AppConfig`, a tick that rotates when the interval has elapsed since the last rotation, jittered through `crate::backoff`. It ships **disabled**: the interval is chosen after prototype 7 measures rotation cost, with the owner-device standing window as the first candidate (Owner answers 10).

**Alternative rejected:** wrapping every release to the holder's endpoint key even for K1. The QUIC session is already authenticated to the holder and encrypted; a second wrap adds a primitive and a review surface for no property K1 needs. K2 is the mode that must survive storage on a third party, so only K2 seals.

### A.5 Requests on `/kinhive/space/0`

Appended after `WindowRenew`, in this order; the protocol PR fixes the positions and nothing is renumbered (FRAME-1, `packages/protocol/src/request.rs:3-6`).

| Request      | Proof        | Right | Served by                                                                                                | Response                                                                           |
| ------------ | ------------ | ----- | -------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `Head`       | owned window | Fetch | the owner's node, and any node with serving activated for that owned v2 Space that holds a verified head | the newest head this node holds for the window's Space, with its certificate chain |
| `KeyRelease` | owned window | Read  | the owner's node (Owner answers 3 and 3a)                                                                | the current key epoch's number and key                                             |

Rules:

- **Who maps what.** `required_right` stays per node (`packages/protocol/src/accept.rs:104`): a node that cannot serve an operation for the window's Space maps it to no right and refuses with `OperationNotImplemented`. An unknown Space and an invalid proof stay indistinguishable (P-CAP-08, 3B `:132`).
- **Third-party verification.** A non-owner node serving `Head` cannot know grant epochs, so it verifies a window against the revoked grant ids in its newest held head instead of the issuer's deny snapshot (R8 `:1198-1203`); the grant-epoch check is the issuing node's alone. The protocol crate gains a `DenyView` implementation over a verified head for this purpose.
- **No new error code.** The five rung-3a codes cover both requests (WIRE `:75-81`).
- **Size.** Every field is a bounded type (MS `:326`, decision 2); the head and the release response are fixed-shape plus the bounded deny registers.
- **Not allocated.** `Page` (Owner answers 5: pages are byte-plane blobs), write submission (#648), catalog (#308/#212), the coverage report (#603), and a server-initiated head subscription (Owner answers 6).

```mermaid
sequenceDiagram
    participant H as Holder (Read)
    participant P as Serving peer (Fetch, serving on)
    participant O as Owner node (K, term 1)
    O->>O: watcher change -> new snapshot -> pages encrypted under key epoch e
    O->>O: sign head (term, e, seq+1, root, prev)
    H->>O: Head(proof = window)
    H->>P: Head(proof = window)
    O-->>H: head (term, e, seq+1)
    P-->>H: head (term, e, seq)
    H->>H: verify chains to K, take highest (term, seq), halt on equal (term, seq) with different roots
    H->>O: KeyRelease(proof = window with Read)
    O-->>H: key epoch e
    H->>P: byte plane: fetch changed pages and ciphertext by hash
    P-->>H: ciphertext
    H->>H: decrypt pages, diff against held snapshot, reconcile, materialise
```

### A.6 The holder path

- **Freshness.** On every mirror-loop tick (`packages/backend/src/config.rs:440`) the holder sends `Head` to the owner and to every serving peer it already knows for the Space, up to `T = 8`, sampling eight at random above that, and accepts per A.2 (R8 `:3276`). The poll cadence is adaptive — slower for a source with no changes and fast again after a change — with jitter through `crate::backoff` (Owner answers 6; exact backoff fixed on the implementation PR). It learns serving peers only from peers it already met for that Space; there is no provider list (#645). The sync status reports which NodeIds were sampled and at which `(term, seq)`; with one source it says freshness is unguaranteed (R8 invariant R9, `:3294`, `:3277`).
- **Key refresh.** On accepting a head whose key epoch exceeds the held key, send `KeyRelease`; until it succeeds, keep the previous snapshot and report `key pending`.
- **Pages.** It fetches the pages whose hashes differ from its held snapshot, verifies each against the root, and keeps the pages of its newest head only.
- **Decryption.** A Read holder decrypts the meaning section with the released key and verifies each fetched blob against the manifest hash (R8 § 14.6 row R8, `:3293`). A Fetch-only holder never decrypts: it mirrors the ciphertext the storage sections name and materialises nothing.
- **Reconciler input.** The decrypted snapshot diff becomes the reconciler's input: the same `IncomingManifestEntry` stream the docs path feeds today (`packages/backend/src/reconciler/engine.rs:10-14`), with a v2 revision marker (`seq` of the head that last changed the entry) in place of the docs timestamp. The reconciler stays an app module and only its input source changes (MS `:241`). TB-DOC-KEY and the name policy run on decrypted paths unchanged (R8 `:1339`).
- **Selection.** `.kinhive-select` narrows what a holder fetches and materialises, as today; it never travels (R8 `:3305`).

**Alternative rejected:** a reader that keeps the full history it can decrypt. It would hand every reader the key history that A.4 confines to the owner, and history is an owner feature in rung 4 (A.3).

### A.7 The two copies and the byte plane for v2

**The serving toggle.** Every node stores a per-Space serving toggle for each owned v2 Space it holds (P-CAP-14). It defaults to **on** on the owner's node, which is the first and often the only source, and to **off** on every other holder, as #451 records. Rung 4 adds the toggle as backend state and its effects below; turning it from the UI, and the offer flow around it, is #606.

**Live set and release.**

- A node's live set for owned v2 Spaces is the content references of the page sets it retains _and_ serves: the sequencer's retained history (A.3), and each serving holder's newest snapshot. A non-serving holder's references protect nothing once its destination write is verified.
- **Serving off:** once a destination file is written and its plaintext verified against the entry, the store copy of its ciphertext is released. A re-materialisation re-fetches by hash from a provider. This is #399's behaviour. A Fetch-only holder materialises nothing, so its store copy is its holding and is never released by this rule; what it keeps is its own storage decision (`idea/backup.md:31`).
- **Serving on:** the store copy stays and is served.
- **Release mechanics.** A release is a staged plan in the existing `pending_blob_reclaims` machinery, with its protection rules unchanged: a hash any live set or any tag still references is never deleted, and a run with an incomplete reference set aborts (`packages/backend/src/services/blob_reclaim.rs:34-45`). That module's "never a blob with no removal behind it" sentence gains its second cause.
- **`document_hashes`.** It is not part of the v2 live set; it keeps serving v1 Spaces until rung 5 deletes it with `iroh-docs` (A.0). The v2 live set is built from manifest content references alone.

**The byte-plane decision for v2 hashes.** Owner answers 7: a fetch of a hash referenced only by owned v2 Spaces is decided by the R6 rule — serve when this node's serving toggle is on for a Space referencing the hash, unless the requester is on the byte-plane deny register of the newest head this node holds for that Space (R8 `:3327-3328`). v1 hashes keep the projected-grant gate, and the 3b shadow keeps running for them (3B `:225-262`). The shadow for v2 hashes reads `input=newest-held-head` (3B `:230`). The share index learns v2 hashes from the storage sections of the pages the node holds.

**Alternative rejected:** keep the projected-grant gate authoritative for v2 too. On a non-owner node it holds no grant for any other holder, so only the owner could ever serve an owned v2 Space: Fetch-only mirrors could not re-offer what they hold (`idea/backup.md:15`), and the Story 70 swarm scenario could not run on v2 at all.

### A.8 Leak and parity tests

- **Per-role wire leak tests** (R8 § 7.5, MS rung-3 harness): for a Fetch-only holder, a Read holder and a stranger, capture every `/kinhive/space/0` response and every blob the node received, and assert: the Fetch-only holder received heads, pages and ciphertext and no key material (R1, R8 `:3286`); the stranger received no `/kinhive/space/0` payload (P-CAP-08; a stranger who knows a hash still gets ciphertext on the byte plane under A.7); a revoked reader cannot decrypt a page sequenced after the rotation and can still decrypt what it held (R4).
- **R10 capture.** A wire capture of any catalog or Space ALPN exchange contains no NodeId that is not the sender, the recipient, one already given to the requester, or the signer of the record carrying it (R8 `:3295`); the deny register and the K2 lookup key carry per-Space keyed hashes, not NodeIds (Owner answers 4).
- **Story 70 parity.** The three-peer harness (`packages/backend/tests/three_peer_swarm.rs`, `packages/backend/tests/three_peer_churn.rs`) runs on owned v2 Spaces with every participant joining the owner directly, because re-share is out of scope: convergence holds and end-to-end latency stays within the 3 s baseline (R8 trigger 1, `:2085`). The v1 transitivity scenario has no v2 analogue in this rung, and the PR says so.
- **Two copies.** A disk measurement on a temporary mirror root: store bytes before and after a verified destination write, with serving off and on (#451 § Verification).

### A.9 Spec promotion — sections, not IDs

No ID is minted by this Canvas. Each statement below is minted from the owning section's next free ID when its implementation lands, bound to the named test, and `node scripts/check-invariants.mjs --write` runs in the same commit.

| Owning section (new or existing)                                         | Statement                                                                                                                                                                                                                                                                                                        | Bound test (implementation target)                                                                         |
| ------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `specs/space-identity.md` — new § "Space Engine"                         | A Space is born v1 or v2 and keeps its engine; an owned v2 Space has a random `K` as its id, creates no `iroh-docs` document, accepts no Write grant, and its invite carries no `DocTicket`.                                                                                                                     | `v2_space_creates_no_docs_namespace`, `v2_invite_carries_no_doc_ticket`, `v2_space_refuses_a_write_invite` |
| `specs/sync-reconciliation.md` — new § "Manifest Log"                    | The owner's node signs one head per change; a holder accepts the highest valid `(term, seq)` and halts a Space's sync on equivocation.                                                                                                                                                                           | `holder_accepts_the_highest_term_then_seq`, `equivocating_heads_halt_the_space`                            |
| `specs/sync-reconciliation.md` § "Manifest Log"                          | History retention: every head and every page set reachable from a retained head are kept by the sequencer until an owner compaction or purge; nothing expires automatically.                                                                                                                                     | `compaction_keeps_every_head_and_drops_old_page_sets`, `tombstone_keeps_the_removed_version_reference`     |
| `specs/sync-reconciliation.md` § "Manifest Log"                          | A v2 holder reconciles from the decrypted snapshot diff; the sync status names the sampled peers and their `(term, seq)`.                                                                                                                                                                                        | `v2_reconciler_input_is_the_decrypted_diff`, `sync_status_reports_sampled_heads`                           |
| `specs/authorization.md` § "Space Control Plane"                         | `Head` requires Fetch and `KeyRelease` requires Read; a non-owner node verifies a window against the revoked grant ids of its newest held head.                                                                                                                                                                  | `head_requires_fetch`, `key_release_requires_read`, `provider_refuses_a_window_revoked_in_its_head`        |
| `specs/authorization.md` — new § "Key Service"                           | A Fetch-only holder receives no key material; a Read holder receives the current key epoch only; the Space secret leaves no node.                                                                                                                                                                                | `fetch_only_holder_receives_no_key_material`, `reader_receives_only_the_current_epoch`                     |
| `specs/authorization.md` § "Key Service"                                 | Removing a Read grant of an owned v2 Space rotates the key epoch in the same batch; the revoked holder cannot decrypt a page sequenced after it.                                                                                                                                                                 | `read_revocation_rotates_in_the_same_batch`, `revoked_reader_cannot_decrypt_after_rotation`                |
| `specs/sync-reconciliation.md` — new § "Serving Toggle and Store Copies" | A v2 file hash is a content reference, not a GC root; serving off releases the store copy after a verified destination write, serving on keeps and serves it.                                                                                                                                                    | `serving_off_releases_the_store_copy_after_verified_write`, `serving_on_keeps_and_serves_the_store_copy`   |
| `specs/authorization.md` § "Space Control Plane"                         | For hashes referenced only by owned v2 Spaces the R6 rule is authoritative: serve when this node's serving toggle is on for a Space referencing the hash, unless the requester is on the byte-plane deny register of the newest head this node holds; no projected peer grant is checked (A.7, Owner answers 7). | `v2_hash_is_refused_to_a_requester_in_the_head_deny_register`                                              |
| `specs/space-identity.md` § "Capability Levels"                          | A Fetch-only capability level exists for owned v2 Spaces at the service layer; the offer flow and UI stay #606.                                                                                                                                                                                                  | `fetch_only_grant_mints_a_fetch_window`                                                                    |
| `specs/space-identity.md` § "Zero-Byte File Handling"                    | On owned v2 Spaces an empty file is an entry with no blob; the v1 zero-byte null sentinel does not apply (R8 `:1086`).                                                                                                                                                                                           | `written_empty_is_not_a_tombstone`                                                                         |
| `specs/sync-reconciliation.md` § "Freeing"                               | SYNC-017 and SYNC-018 apply to v1 Spaces; for an owned v2 Space, serving off releases the store copy after a verified destination write and a freed path follows the A.7 release rule.                                                                                                                           | `serving_off_releases_the_store_copy_after_verified_write`                                                 |

- The byte-plane rule for v2 hashes is confirmed in Owner answers 7 and mints with the rung.
- `WIRE.md` gains the head, the term certificate, the page format, the K2 envelope, the two request rows and the Status update in the protocol PR (Task 0), not in this Canvas.
- AUTH-006, AUTH-007, AUTH-008 and AUTH-010 are scoped to v1 hashes in the same implementation commit; the owned-v2 byte-plane rule above is its own minted statement.

---

## S — Steps / Tasks

The tasks are ordered by dependency. Task 0 can start: Owner answers 1 fixes the library set and review plan, and Owner answers 2 runs prototypes 5 and 2 before the constants are fixed on the protocol PR. Where an answer leaves a condition (Q9's release-record test, Q10's prototype 7), the Canvas names the provisional branch.

### Task 0 — Protocol PR: heads, pages, keys and two requests

- **Files:** `packages/protocol/src/` (a `head` module, a `page` module, a `key` module; `request.rs` gains two variants), `packages/protocol/WIRE.md`, `packages/protocol/tests/`.
- **Shape:** the term certificate (signed by `K`, naming device and term, with the reserved device-set slot R8 `:1137` names); the signed head with its own domain tag, both deny registers (Owner answers 4 encoding) and the optional `envelopes` hash when K2 is on; the page with its storage section and SIV-encrypted meaning section; the content chunk format; the K2 envelope; `Head` and `KeyRelease` appended in that order; a `DenyView` over a verified head. Domain-tag strings are proposed on the PR and confirmed there, as 3b did for the chain hash (3B `:326-334`).
- **Tests:** `head_and_key_release_follow_window_renew`, `head_signature_chains_to_k`, `lower_term_head_is_rejected`, `equal_term_seq_with_different_roots_is_equivocation`, `unchanged_page_keeps_its_hash_within_an_epoch`, `rotated_page_changes_hash`, `storage_section_names_every_ciphertext_hash`, `every_head_field_is_bounded_before_allocation`.
- **Completion:** the crate encodes and verifies heads, pages and envelopes, and `cargo test -p kinhive-protocol` is green.

### Task 1 — owned v2 Space creation, identity and invite

- **Files:** `packages/backend/src/config.rs` (the creation flag), `packages/backend/src/services/share_service/lifecycle.rs`, `packages/backend/src/services/share_service/invites.rs`, `packages/backend/src/protocol/entitlement_claim.rs`, a key store under `packages/backend/src/`.
- **Shape:** A.1. `K` and the Space secret are generated at creation and stored in the key store; the device certificate and the term-1 certificate are issued; the creation event records the engine. A Write invite for an owned v2 Space is refused. The Fetch-only grant level exists for owned v2 Spaces.
- **Tests:** `v2_space_creates_no_docs_namespace`, `v2_invite_carries_no_doc_ticket`, `v2_space_refuses_a_write_invite`, `engine_is_fixed_at_creation`, `fetch_only_grant_mints_a_fetch_window`.
- **Completion:** an owned v2 Space exists end to end without an `iroh-docs` namespace, and v1 behaviour is unchanged.

### Task 2 — The key service

- **Files:** a key-service module under `packages/backend/src/services/`, its reducer under `packages/backend/src/domain/`, `packages/backend/src/services/revocation_service.rs` (rotation in the removal batch), `packages/backend/src/protocol/space.rs` (`KeyRelease` dispatch).
- **Shape:** A.4, with the answers in Owner answers 3/3a, 8, 9 and 10: an owner device in standing releases (live-term holder always); one rotation per batch that removes a Read grant; skip only once a test proves the release record complete (provisionally no skip); scheduled rotation present and disabled. K2 behind its per-Space option, off by default.
- **Tests:** `key_release_requires_read`, `fetch_only_holder_receives_no_key_material`, `reader_receives_only_the_current_epoch`, `read_revocation_rotates_in_the_same_batch`, `scheduled_rotation_is_disabled_by_default`, `k2_envelope_opens_only_for_its_holder`, `purge_destroys_every_epoch_key_and_the_space_secret`.
- **Completion:** a Read holder can decrypt the current snapshot, and a revoked one cannot decrypt a later page.

### Task 3 — The sequencer: snapshots, heads, retention and compaction

- **Files:** a manifest-log module under `packages/backend/src/services/`, `packages/backend/src/fs/watcher.rs` (v2 output), the event store's new events.
- **Shape:** A.2 and A.3. The watcher's v2 output becomes snapshot changes; one head per change; tombstones keep the removed version reference; compaction is a service operation and an owner-only API call; purge goes through the existing purge path with crypto-shredding added.
- **Tests:** `one_head_per_sequenced_change`, `tombstone_keeps_the_removed_version_reference`, `written_empty_is_not_a_tombstone`, `compaction_keeps_every_head_and_drops_old_page_sets`, `history_bytes_stay_in_the_sequencer_live_set_until_compaction`.
- **Completion:** an owned v2 Space's history is kept and pruned exactly as A.3 states.

### Task 4 — The holder path

- **Files:** `packages/backend/src/protocol/space.rs` (`Head` dispatch and its third-party `DenyView`), `packages/backend/src/services/share_service/mirror_sync.rs` (the v2 branch), `packages/backend/src/reconciler/` (input source only), the sync-status projection.
- **Shape:** A.6 with demand-scoped `Head` polling on the mirror-loop tick, adaptive per Owner answers 6.
- **Tests:** `holder_accepts_the_highest_term_then_seq`, `equivocating_heads_halt_the_space`, `provider_refuses_a_window_revoked_in_its_head`, `head_requires_fetch`, `v2_reconciler_input_is_the_decrypted_diff`, `sync_status_reports_sampled_heads`, `one_known_source_declares_freshness_unguaranteed`.
- **Completion:** a second node mirrors an owned v2 Space from heads and pages alone.

### Task 5 — The byte plane, the serving toggle and the two copies

- **Files:** `packages/backend/src/protocol/blob_auth.rs`, `packages/backend/src/services/share_service/sync_registration.rs` (share index from storage sections), `packages/backend/src/services/blob_reclaim.rs` (the release plan and the v2 live set), the serving-toggle state.
- **Shape:** A.7 with the byte-plane rule confirmed in Owner answers 7. `document_hashes` stays for v1 and is not consulted for v2.
- **Tests:** `serving_off_releases_the_store_copy_after_verified_write`, `serving_on_keeps_and_serves_the_store_copy`, `rematerialisation_refetches_a_released_hash`, `release_never_deletes_a_hash_another_live_set_references`, `v2_hash_is_refused_to_a_requester_in_the_head_deny_register`, `v2_live_set_does_not_read_documents`.
- **Completion:** the #399 measurement shows one copy with serving off and two with serving on.

### Task 6 — Leak tests and parity

- **Files:** a new `packages/backend/tests/space_v2_leaks.rs`; v2 variants of the three-peer harness.
- **Shape:** A.8.
- **Tests:** `fetch_only_holder_receives_no_key_material_on_the_wire` (wire capture), `stranger_receives_no_payload`, `revoked_reader_cannot_decrypt_after_rotation`, `no_response_carries_a_foreign_node_id`, the v2 swarm and churn scenarios.
- **Completion:** the leak battery is green, and the parity run's convergence and latency are recorded on #451 against the 3 s baseline.

### Task 7 — Spec sections and gates

- **Files:** `specs/space-identity.md`, `specs/sync-reconciliation.md`, `specs/authorization.md`, `specs/invariants.md` (generated).
- **Shape:** A.9, all in one commit with the regenerated index.
- **Completion:** every statement names a bound test, and `pnpm check:spec-links` passes.

### Cross-check

| Requirement                     | Tasks   | Proving tests                                                                                            |
| ------------------------------- | ------- | -------------------------------------------------------------------------------------------------------- |
| R1 engine flag                  | 1       | `v2_space_creates_no_docs_namespace`, `engine_is_fixed_at_creation`                                      |
| R2 manifest log                 | 0, 3    | `head_signature_chains_to_k`, `one_head_per_sequenced_change`                                            |
| R3 retention                    | 3       | `compaction_keeps_every_head_and_drops_old_page_sets`, `tombstone_keeps_the_removed_version_reference`   |
| R4 key service                  | 2       | `read_revocation_rotates_in_the_same_batch`, `reader_receives_only_the_current_epoch`                    |
| R5 requests                     | 0, 2, 4 | `head_and_key_release_follow_window_renew`, `head_requires_fetch`, `key_release_requires_read`           |
| R6 holder path                  | 4       | `holder_accepts_the_highest_term_then_seq`, `v2_reconciler_input_is_the_decrypted_diff`                  |
| R7 two copies                   | 5       | `serving_off_releases_the_store_copy_after_verified_write`, `serving_on_keeps_and_serves_the_store_copy` |
| R8 no plaintext to a non-reader | 6       | `fetch_only_holder_receives_no_key_material`, `revoked_reader_cannot_decrypt_after_rotation`             |
| R9 parity                       | 6       | v2 swarm and churn runs against the 3 s baseline                                                         |
| R10 spec                        | 7       | `pnpm check:spec-links`, `check-invariants` freshness                                                    |

### Idea-layer rows this rung touches

| MAP row     | What rung 4 makes true                                                                                                                                         | What stays with another card                                 |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| P3, B1, B8  | On an owned v2 Space a Fetch-only holder holds ciphertext and pages, receives no key, and cannot read; the leak test pins it.                                  | The offer flow and the UI (#606).                            |
| P10, B2, B3 | A `{Fetch}` grant exists for owned v2 Spaces and pulls without read.                                                                                           | Choosing pull-only as a level in the product surface (#606). |
| B4, B6, B7  | Holding a v2 copy carries no authority; the byte-plane decision checks no grant (Owner answers 7); a copy can serve the owner's node like any other requester. | —                                                            |
| B5          | A holder serves an owned v2 Space it holds under its own toggle.                                                                                               | The user-facing switch (#606).                               |
| B9          | —                                                                                                                                                              | The offer flow is #606 entirely.                             |
| R18         | Signed heads, highest `(term, seq)`, equivocation halts.                                                                                                       | Writer signatures inside the log (#648).                     |
| W4          | On an owned v2 Space nothing becomes official except a head the owner's node signs, because only that node writes.                                             | Remote writers sequenced by the owner (#648).                |
| W9          | No v2 path hands out whole-Space write material: an owned v2 Space has no namespace secret and refuses Write.                                                  | Enforcing the bounded write scope at sequencing (#648).      |
| W10         | One head chain and one key epoch per owned v2 Space: a write cannot carve the audience.                                                                        | —                                                            |

---

## O — Out of Scope

Each item names where it belongs.

- **Rung 5 (#647).** Removing `iroh-docs` and `iroh-gossip`, deleting `document_hashes`, migrating or archiving v1 Spaces, and backfilling windows for v1 grants created before the 3b mount (3B `:430`): v2 grants are all minted with windows, so the backfill concerns v1 only.
- **W1 and remote writes (#648).** Write submission, requests that present a path, cross-line moves and the two-window proof shape (3B `:430`, `:484`), writer-signed operations (P-CAP-18), per-writer quotas, who besides the owner holds the Space secret, and the retirement of `ShareMode::Write`.
- **Owner devices beyond one.** Term handover and the sequencer lease (P-CAP-17), owner-device standing for a second device (P-CAP-30), restricting issuance to certified owner devices (P-CAP-35, 3B `:430`), and owner-device retirement (P-CAP-20). No card exists for these yet; the PR body names them for the owner.
- **Grant edits.** A grant-epoch bump and atomic line-set re-issuance after an edit (3B `:430`, `:323`): no rung-4 requirement edits a grant. No card exists yet; the PR body names it.
- **Identity and recovery (#649).** `root_i`, the seed and the recovery kit's key-service snapshot (P-CAP-33).
- **Backup offer and the switch in the UI (#606).** The offer flow, quotas, the HTTP/UI surface for the Fetch-only grant level and the serving-toggle UI, and honest display; rung 4 keeps the service-layer grant level only.
- **Frozen Spaces (#603).** No head chain, no epochs; nothing here applies.
- **Byte-plane cutover for v1 hashes.** The 3b cutover card, unchanged.
- **Elsewhere.** Catalog admission #308, content view #212, re-share semantics #193, rung 6 publication, Store contracts and possession audits (R5 Phase 6), existence privacy and the publication switch (#461).

---

## N — Norms

- Follow `spdd/template/backend-norms.md` and `.github/instructions/backend.instructions.md`; services follow `.github/instructions/services.instructions.md`.
- Event sourcing: engine choice, key-service mutations, heads, compaction and the serving toggle go through `emit_strict`, pure reducers and projections. Secret bytes never enter an event payload.
- The protocol crate imports no axum, rusqlite, iroh-docs, iroh-blobs or app domain type; storage enters through traits the app implements (MS `:85`).
- Cryptography uses only the audited library set chosen on the protocol PR under Owner answers 1, with explicit domain separation per artefact kind and test vectors per primitive (R8 `:2242`).
- Every retry, poll or rotation delay draws its wait through `crate::backoff`.
- Code comments describe current behaviour, not rung history.
- Commits carry `SPDD: full`, `Story: #451` and `Instructions-Read:` trailers and never use `--no-verify`.

---

## S — Safeguards / Verification

### Safeguards

- No v1 path changes behaviour.
- No owned v2 Space creates an `iroh-docs` namespace or emits a `DocTicket`.
- No key material reaches a Fetch-only holder, and the Space secret leaves no node.
- No head or key leaves `/kinhive/space/0` before the proof is verified; byte-plane pages and blobs follow the A.7 rule.
- No discriminant is allocated beyond `Head` and `KeyRelease`, and nothing is renumbered.
- No constant is introduced that this Canvas or the owner's answer to an open question does not name: chunk size, page size, padding, the rotation interval and any automatic history horizon come from the answers, never from the implementation.
- No spec ID is minted before its test exists.
- No `document_hashes` call is added; v2 never reads it.

### Verification

| Command                                                                  | Evidence                                                           |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------ |
| `cargo fmt --manifest-path packages/backend/Cargo.toml --all --check`    | Clean                                                              |
| `cargo clippy --workspace --tests -- -D warnings`                        | Clean                                                              |
| `cargo test -p kinhive-protocol`                                         | Task 0 crate tests                                                 |
| `pnpm test:backend`                                                      | Tasks 1–6 backend tests; `space_v2_leaks.rs` green                 |
| `node scripts/check-invariants.mjs --write` then `pnpm check:spec-links` | Index fresh, every new statement bound                             |
| v2 swarm and churn runs on the three-peer harness                        | Convergence and latency against the 3 s baseline, recorded on #451 |
| Temporary mirror root, serving off and on                                | Store bytes before and after a verified write, recorded on #451    |

---

## Open questions

Each question names what it blocks, the options with their costs, the recommendation, and its provisional branch; all 13 are answered in § Owner answers, and the question text stays as the record of the options put to the owner.

1. **The cryptography library set and the external review (blocks Task 0).** R8 leaves both open (R8 `:2450`, `:2338`) and asks for an external review before the Phase 3 gate (R8 `:2242`).
   - (a) One audited family for AEAD, deterministic page encryption, KDF and K2 sealing, chosen on the protocol PR with test vectors; review by an outside reviewer before v2 leaves the owner's hosts.
   - (b) The same family, with the review deferred until the wire freeze (MS `:327`).
   - Recommendation: (a). The review is cheapest before the freeze, when nothing in the field depends on the format. This Canvas did not verify any crate's version, audit status or licence; Task 0 does.
   - Provisional branch: none — Task 0 waits for the answer.
2. **Chunk size, page size and padding (blocks Task 0).** Prototypes 5 and 2 decide them (R8 `:2271`, `:2268`); padding is a per-Space option in R8 (`:1311-1312`).
   - (a) Run both prototypes, then fix the constants on the protocol PR.
   - (b) Ship provisional constants and re-measure later, which changes the page and chunk hashes of every owned v2 Space at the change.
   - Recommendation: (a), because both constants enter the hashes of every owned v2 Space.
   - Provisional branch: none for the constants; padding ships off.
3. **Key release with a single owner device.** P-CAP-19 requires the key-release role, and P-CAP-30 lets only the current sequencer issue it, never to itself (R8 § 11.4 `:2984`; text before R9). A Space with one owner device — every Space in rung 4 — therefore has nobody who may release.
   - (a) The device holding the live term releases without a separate role. A zombie whose term was superseded releases nothing, which keeps protection (v) (R8 `:1611`). Cost: P-CAP-19 gains a sentence, and the separate role binds only from the second device onward.
   - (b) An owned v2 Space with readers requires a second certified owner device before any release. Cost: no single-device owner can share for reading.
   - (c) Allow self-issuance for the sequencer. Cost: reopens the mutual-renewal reasoning P-CAP-30 closed.
   - Recommendation: (a).
   - Provisional branch: (a).
4. **The deny projection and K2 lookup against R10.** A head listing revoked NodeIds, or an envelope map keyed by NodeId, puts NodeIds on the Space ALPN inside a record those NodeIds did not sign, which R10 forbids (R8 `:3295`).
   - (a) Carry NodeIds in clear and amend R10. Cost: any holder learns who was revoked.
   - (b) Carry a per-Space keyed hash of each NodeId (tag, `K`, NodeId); a provider hashes the requester and compares. Cost: whoever already knows a NodeId can test whether it was revoked from that Space; nobody learns a NodeId it did not know.
   - (c) Carry no byte-plane register and rely on epoch rotation alone. Cost: every provider serves a revoked peer the old ciphertext it can name, which R8 already treats as best effort (R8 `:3315`), with no hint at all.
   - Recommendation: (b), for both the deny register and the K2 lookup key.
   - Provisional branch: (b).
5. **The `Page` request (#451 scope item 3).** Pages are byte-plane blobs (WIRE `:16`), addressed by hashes the head's root commits to.
   - (a) Do not allocate `Page`; append it later if a need appears, which FRAME-1 makes free.
   - (b) Allocate `Page` now as a control request returning one page. Cost: a permanent discriminant duplicating the byte plane, and a page then sits behind a capability WIRE says the byte plane never carries.
   - Recommendation: (a) — the rung-3b rule that an unneeded operation is not reserved (3B `:145`).
   - Provisional branch: (a).
6. **Head distribution.** R8 describes an owner-pushed subscription (R8 `:1039`); the owner's 3b answer made control connections demand-scoped and said a subscription reopens the idle rule (3B `:186`).
   - (a) Demand-scoped `Head` polling on the existing 3 s mirror-loop tick. Cost: up to one tick of extra latency, measured by the parity run.
   - (b) A `server_streaming` subscription (MS `:135`). Cost: a new idle rule, a held permit model, and one more discriminant.
   - Recommendation: (a) now; (b) only if trigger 1 fires on the parity run.
   - Provisional branch: (a).
7. **The byte-plane decision for v2 hashes.** 3b keeps the projected-grant gate authoritative and makes cutover its own card (3B `:240-244`).
   - (a) For hashes referenced only by owned v2 Spaces, the R6 rule is authoritative from rung 4; v1 hashes keep the gate and the cutover card. Why it is safe: v2 bytes are ciphertext under per-Space keys, which is the property R6 rests on (R8 `:3311-3313`); v1 bytes are plaintext.
   - (b) Keep the gate for v2. Cost: only the owner's node serves v2, so no Fetch-only holder can re-offer and the Story 70 swarm cannot run on v2.
   - Recommendation: (a).
   - Provisional branch: (a).
8. **Rotation coalescing (R8 `:2413`, Open).**
   - (a) One rotation per batch that removes at least one Read grant.
   - (b) One rotation per interval for every revocation inside it. Cost: an interval nobody has chosen, and a longer window for the just-revoked reader.
   - Recommendation: (a) until a measurement shows rotation cost matters (trigger 7).
   - Provisional branch: (a).
9. **Skipping a rotation when no key was released to the revoked holder (R8 `:2413`, Open).**
   - (a) Always rotate.
   - (b) Skip when the key service's release events show no K1 release and no sealed K2 envelope for that grant. A holder that never had a key cannot read the current pages, and a key copied from another reader is not stopped by rotation either, because that reader also gets the new key. Cost: the skip trusts the completeness of the release record.
   - Recommendation: (b), once the release record is proven complete by a test.
   - Provisional branch: (a).
10. **The scheduled-rotation interval (R8 `:1223`, trigger 7, prototype 7 at `:2273`).**
    - (a) Pick it after prototype 7 measures rotation cost.
    - (b) Tie it to the owner-device standing window (default: the maximum window, P-CAP-30 as amended), because protection (iv) works only together with (v) (R8 `:1610`). Cost: the number is inherited, not measured.
    - Recommendation: (a), with (b) as the candidate the prototype tests first.
    - Provisional branch: the mechanism ships disabled.
11. **Grant-log compaction (R8 `:2412`, Open, a Phase 2 item).** Rung 4 adds no grant log to the heads; the 3b issuance records keep their P-CAP-29 retention (3B `:213`).
    - Recommendation: leave it with whichever card puts grants into the head log; rung 4 adds nothing that grows it.
    - Provisional branch: no grant log in heads.
12. **Per-writer quotas at the sequencer (R8 `:2416`, Open).** No remote writer exists on v2 in rung 4 (A.1).
    - Recommendation: #648 makes a per-writer quota a precondition of enabling remote writes on v2.
    - Provisional branch: v2 refuses Write grants.
13. **An automatic history horizon (A.3 item 2).** The rule keeps history until the owner compacts or purges.
    - (a) No automatic horizon; compaction is manual.
    - (b) A per-Space horizon with a default, after which compaction runs by itself. Candidate anchor: the 90 days P-CAP-29 already uses for window audit, so a grant's audit context and the history it touched expire together.
    - Recommendation: (a) in rung 4, revisited when the sequencer's measured disk growth on a real Space is known.
    - Provisional branch: (a).

> **Owner answers (2026-12-17):** all 13 open questions answered — Q1–Q3, Q5–Q8 and Q10–Q13 (a); Q4 and Q9 (b). Owner answer 3 is amended by Owner answer 3a (Opus review 04). See § Owner answers.

---

## Owner answers (2026-12-17)

1. **The cryptography library set and the external review.** Answered (a): one audited family for AEAD, deterministic page encryption, KDF and K2 sealing, chosen on the protocol PR with test vectors, and an external review by an outside reviewer before v2 leaves the owner's hosts; the review is not deferred to the wire freeze. This fixes the library set and the review plan for Task 0.
2. **Chunk size, page size and padding.** Answered (a): run prototypes 5 and 2, then fix the constants on the protocol PR. Padding ships off. Both content and page constants enter the hashes of every owned v2 Space, so they are fixed before Task 0's protocol PR.
3. **Key release with a single owner device.** Answered (a): the device holding the live term releases without a separate key-release role; a zombie whose term was superseded releases nothing, which keeps protection (v). P-CAP-19 gains the single-device exception, and the separate role binds only from the second owner device onward.

   3a. **Amendment (2026-12-17, Opus review 04 adopted under the owner's instruction "zapisz jak opus rekomenduje").** The clause "the separate role binds only from the second owner device onward" is void: the key-release role is removed. Key release is performed by a non-revoked owner device in standing that holds the current epoch key; the device holding the live term is always in standing. It is never obtainable through Mint. For a multi-device owner, the current sequencer records each owner device's last authenticated contact; a device silent for longer than the standing window (default: the maximum window) loses standing, and the sequencer then stops sequencing its mint records, delivering epoch keys to it and accepting its liveness receipts, until the owner re-admits it on the sequencer, which is an event; no non-sequencer device confers standing. Revoking an owner device rotates the epoch. Rung 4 behaviour is otherwise unchanged. R8 § 15 records the amendment and its reason.

4. **The deny projection and K2 lookup against R10.** Answered (b): both carry a per-Space keyed hash of each NodeId, `H(tag, K, NodeId)`; a provider hashes the requester's NodeId and compares it against the newest held head, and a K2 holder looks up its envelope by the same hash. Residue: whoever already knows a NodeId can test whether it was revoked from that Space; nobody learns a NodeId it did not know.

5. **The `Page` request.** Answered (a): do not allocate `Page`; pages are byte-plane blobs, and the request enum is append-only if a need appears later.

6. **Head distribution.** Answered (a): demand-scoped `Head` polling on the mirror-loop tick; no server-initiated subscription. The owner also directs an adaptive poll cadence rather than a fixed 3 s tick for rarely changing sources (exact backoff and cap fixed on the implementation PR).

7. **The byte-plane decision for v2 hashes.** Answered (a): for hashes referenced only by owned v2 Spaces the R6 rule is authoritative from rung 4; v1 hashes keep the projected-grant gate and the 3b cutover card. Why it is safe: v2 bytes are ciphertext under per-Space keys, which is the property R6 rests on; v1 bytes are plaintext.

8. **Rotation coalescing.** Answered (a): one rotation per batch that removes at least one Read grant. Interval-based coalescing waits until a measurement shows it is needed.

9. **Skipping a rotation when no key was ever released.** Answered (b): skip the rotation when the release record shows no K1 release and no sealed K2 envelope for the grant, once a test proves the release record complete; until that test exists the provisional branch is (a), always rotate.

10. **The scheduled-rotation interval.** Answered (a): pick it after prototype 7 measures rotation cost, with the owner-device standing window as the first candidate the prototype tests; the mechanism ships disabled.

11. **Grant-log compaction.** Answered: recommendation adopted — leave compaction with whichever card puts grants into the head log; rung 4 adds nothing that grows it.

12. **Per-writer quotas at the sequencer.** Answered: recommendation adopted — #648 makes a per-writer quota a precondition of enabling remote writes on v2; rung 4 refuses Write grants.

13. **An automatic history horizon.** Answered (a): no automatic horizon in rung 4; compaction stays manual, revisited when the sequencer's measured disk growth on a real Space is known (candidate anchor: the 90-day P-CAP-29 retention).
