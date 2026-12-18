# REASONS Canvas — Story #41: the frozen Space (publish, detach and read-only serving)

| Field      | Value                                                                                                                                                     |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Canvas ID  | GH-41-202612180206-[Canvas]-frozen-space                                                                                                                  |
| Story      | #41                                                                                                                                                       |
| Status     | Draft — five open questions for owner review before implementation (§ Open questions)                                                                     |
| Analysis   | `spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md`, `spdd/analysis/GH-571-202611230200-[Analysis]-frozen-space-successor-republication.md`    |
| Shape      | `spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md`, `spdd/prompt/GH-374-202612090145-[Canvas]-rung-3b-production-mount.md` |
| Norms      | `spdd/template/backend-norms.md`, `spdd/template/frontend-norms.md`                                                                                       |
| Safeguards | `spdd/template/global-safeguards.md`                                                                                                                      |

This Canvas specifies the frozen Space kind: one creation path that publishes a Space frozen, the holder's accept, the publisher-side detach, read-only serving, refusal of every mutation, and the easier-start coverage count with its sole-holder alert. It is increment I5 of the conformance map (MAP `:172`), whose prerequisite is I1 — rung 4. The Canvas is normative for the frozen implementation, not for today's code: current behaviour is cited as evidence that a gap exists.

**Path convention.** Every citation was checked at `70fc48a1f8305aa194b27178f3e514d8270b0815` (origin/main). Paths are repo-relative. Short labels:

- **FZ** = `spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md`
- **SUC** = `spdd/analysis/GH-571-202611230200-[Analysis]-frozen-space-successor-republication.md`
- **A3A** = `spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md`
- **A30** = `spdd/analysis/GH-374-20261130-[Analysis]-discover-and-frozen.md`
- **MAP** = `spdd/analysis/GGQPA-XXX-20261214-[Analysis]-idea-conformance-map.md`
- **3B** = `spdd/prompt/GH-374-202612090145-[Canvas]-rung-3b-production-mount.md`
- **R4C** = `spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md`
- **WIRE** = `packages/protocol/WIRE.md`

Older records name this story by its pre-recreate number #603 (3B `:270`, `:433`; R4C `:371`; MAP `:172`); every such reference means this Canvas.

**Frozen Spaces only.** Every Space this Canvas creates is a frozen Space. A frozen Space has no owner after publication, no head chain, no terms, no epochs, no deny list and no purge (WIRE `:28`). Wherever this text names an owned-Space mechanism (an owned window, a head, an epoch, a deny list), it names it to say the frozen kind does not use it.

---

## R — Requirement

A publisher publishes a Space frozen, hands it to a declared initial holder set that may be empty, and detaches; every holder keeps verifying and serving it read-only after no authority remains.

The story is complete when:

1. **Publish.** One creation path builds a frozen publication from a source root: the pages and blobs, the envelope `{space: K, kind: frozen, root: R, issued_at, signature}` signed by `K`, and one termless receipt per declared holder, for an empty and a non-empty holder set (A.1, A.2).
2. **Storage.** The envelope, the receipts and every holding are their own object kind, keyed by the publication `(K, R)`, event-sourced and restored after a restart; a second bundle under the same `K` is a different publication and is never merged (A.3).
3. **Accept.** A holder verifies the bundle once, offline, and records a local acceptance `{receipt_id, accepted_at, quota_bytes, serving}` after the informed-consent copy; a bearer holder with no receipt accepts the same terms bound to `(K, R)` (A.4).
4. **Release.** A declared holder with Read receives the manifest key over a holder-bound session; no one receives the Space secret (A.5).
5. **Detach.** The publisher's node destroys `K`, runs no watcher and no read-sync for the publication, drops the owner-side state and stays an ordinary serving holder (A.6).
6. **Read-only serving.** A fetch of a hash referenced only by frozen holdings is decided by the frozen rule — serve if held, serving is on and local policy allows — with no receipt presented and no grant consulted (A.7).
7. **Mutation refused.** Every write path is refused for a frozen publication before any byte reaches disk (A.8).
8. **Coverage, easier start.** Each holder computes a per-piece count over itself and the serving peers it already knows, reports it, and raises the sole-holder alert at a count of one (A.9).
9. **Spec.** The sections named in A.10 carry the frozen statements, minted when the implementation lands and each bound to a named test.

---

## E — Existing Context

### Prerequisites that already landed (prerequisites, not tasks)

- **Rung 3a — the frozen receipt and its verifier** (commit `9576fbff`). `FrozenReceiptBody` carries `version`, `space`, `root`, `holder`, `rights`, `receipt_id` and `issued_at` (`packages/protocol/src/frozen.rs:67`); `sign_receipt` refuses a signer that is not `K` (`packages/protocol/src/frozen.rs:109`); `verify_receipt` checks the version, the `(K, R)` binding and the signature under `K`, and nothing else (`packages/protocol/src/frozen.rs:173`). `ReceiptRights` accepts only `{Fetch}` and `{Fetch, Read}` (`packages/protocol/src/rights.rs:158`; WIRE `:166`). WIRE § Frozen receipt is written (WIRE `:135-152`).
- **Rung 3b — the admission predicate and its call site** (commit `20c659b1`). `admit_coverage` is the only consumer of a receipt (`packages/protocol/src/frozen.rs:134`); the backend call site holds a `HeldPublications` map keyed by `K` that is always empty today (`packages/backend/src/protocol/coverage.rs:5`, `packages/backend/src/protocol/coverage.rs:46`). The Space ALPN refuses a frozen proof at dispatch (`packages/backend/src/protocol/space.rs:80`). AUTH-048 binds the predicate (`specs/authorization.md:329`).
- **The vocabulary.** CORE / OWNED / FROZEN profiles and "a Space is born owned or frozen; nothing converts in place" (WIRE `:24-30`); the byte plane carries no capability and, for a frozen Space, "the decision is local policy alone" (WIRE `:16`); a frozen Space may appear as a receipt-free offer keyed by `(K, R)` (WIRE `:170`, A30 `:78`).

### The prerequisite that has not landed — rung 4 (#27, PR #87, open)

This Canvas reuses the owned v2 engine instead of building a second one: the page format with its plaintext storage section and encrypted meaning section, the content chunk format, the audited cryptography family, the local key store, a Space identity that is a random `K` with no `iroh-docs` namespace, the serving toggle and the R6 byte-plane rule for v2 hashes (R4C A.1 `:106-115`, A.2 `:117-135`, A.4 `:157-174`, A.7 `:223-237`, Task 0 `:275-280`, Owner answers 1, 2 and 7 `:490-502`). Implementation of this Canvas starts after rung 4 merges; MAP `:172` names I1 as I5's prerequisite. The issue's `## Depends on` lists rung 3a and the byte plane only, and the PR body flags the missing rung-4 edge.

### What the Space path is today

- **Creation.** `create_share` creates an `iroh-docs` document and, with a root, starts bidirectional sync (`packages/backend/src/services/share_service/lifecycle.rs:33`; `specs/space-identity.md` § "Space Creation"). There is no frozen creation path and no frozen object in the backend (MAP `:65`, `:132`).
- **Live machinery.** The watcher starts per Space (`packages/backend/src/fs/watcher.rs:476`) and stops per Space (`packages/backend/src/fs/watcher.rs:722`); read-sync and bidirectional sync start in `packages/backend/src/services/share_service/sync_registration.rs:112` and `packages/backend/src/services/share_service/sync_registration.rs:183`; the mirror loop is `sync_read_mirror_once` (`packages/backend/src/services/share_service/mirror_sync.rs:56`).
- **Removal.** `remove_share` (`packages/backend/src/services/share_service/lifecycle.rs:135`) is local, persists across restart and reclaims blobs (SPACE-004 `specs/space-identity.md:98`, SPACE-007 `specs/space-identity.md:114`, SPACE-009 `specs/space-identity.md:118`).
- **Byte plane.** `authorize_blob_access` allows a fetch only for a peer with a projected grant for a share referencing the hash (`packages/backend/src/protocol/blob_auth.rs:356`; AUTH-007 `specs/authorization.md:59`), so a frozen holder could fetch nothing (FZ `:189`).
- **Write paths.** A Write invite shares the document with `ShareMode::Write` (`packages/backend/src/services/share_service/invites.rs:125`); the re-share write-forward ALPN applies a downstream write (`packages/backend/src/protocol/reshare_write.rs:171`; mounted in `packages/backend/src/startup.rs:285` beside the Space ALPN); the watcher publishes local changes of an owned root.
- **Observability.** `GET /api/shareSyncProgress` (`packages/backend/src/routes.rs:221`) and `GET /api/contentProviders` (`packages/backend/src/routes.rs:203`); provider state, demotion and parking follow `specs/sync-reconciliation.md` § "Content Provider Registry" and § "Multi-Source Download".

### Gaps this story closes

- No frozen envelope type, no bundle verifier and no publish path.
- No storage for a frozen publication, a receipt or an acceptance record.
- No detach, and no node that holds a publication for `HeldPublications` to see.
- No serving rule that lets a holder with no grant serve a frozen hash.

---

## A — Approach

### A.0 Settled decisions — encode it, do not re-open

The owner's § 10 picks from the 2026-11-23 review, quoted from FZ `:252-271`:

> **Q1.** "**Answered: (a), a distinct kind.** A head inherits acceptance rules a frozen Space cannot use (term/seq ordering, equivocation halts, freshness); a distinct kind makes "no successor exists" a type fact, and the verifier shares only the signature and Merkle steps with the owned path." — encode it, do not re-open.

> **Q2.** "**Answered: (a), destroyed — with the owner's caveat.** Nothing post-freeze ever signs under `K` (receipts and the envelope are already issued, and re-publication is a new Space), so a surviving `K` can only mint equivocating bundles and forge coverage-plane admissions; destruction makes "the receipt set is closed" and "no equivocation" cryptographic facts rather than promises — **for an honest publisher**." Caveat: "a malicious publisher may simply not destroy `K`, and no one can verify destruction. The design therefore does not rest safety on it — a second bundle under one `K` is detectable equivocation, treated as a different Space sharing an identity key (§ 3), never merged, and a receipt minted by a surviving `K` is an indistinguishable forgery: receipt-gating is honest-client machinery, not a wall." Consequence: "any future re-identification of this Space is a re-publication, and no fresh receipts can ever be minted — later joiners arrive as bearer holders outside the coverage exchange (§ 5)." — encode it, do not re-open.

> **Q3.** "**Answered: (a), the manifest key only.** With the epoch misnomer removed (the key is the manifest key, § 5) the entries already carry every content key, so the secret buys a reader nothing it needs; its only extra power — re-deriving a content key from a plaintext hash — is the residue invariant R5 already concedes, and with no epoch to rotate it would be permanent for every holder rather than bounded as it is in an owned Space." Residual: "the publisher's own copy of the secret is the only one outside the read set; whether the detach destroys it is § 9 work — Q2 settles `K` only." — encode it, do not re-open (the residual is Open question 3).

> **Q4.** "**Answered: (a), receipt-gated.** Everything between trusted peers only, as everything in kinhive: "who holds what" is holder-set metadata, and an open exchange leaks the receipt set's existence to anyone who can name a hash. An optional open-exchange mode is not forbidden by this record — the default stays safe." — encode it, do not re-open.

> **Q5.** "**Answered: (a), and silently.** The publisher's node becomes an ordinary serving holder by default without being asked — availability is a structural constant only while holders seed, and the publisher is the cheapest seed there is; a user that wants it gone removes the Space exactly as it removes any other Space (SPACE-004's local path)." — encode it, do not re-open.

> **Q6.** "**Answered: (a), inferred from the other picks** (flag if the inference is wrong). The coverage exchange is trusted-only by Q4's answer, so NodeId-bearing receipts and reports stay inside a set that is trusted anyway; per-Space holder keys remain the L1 rung of the chain-privacy ladder and land for every Space kind together, not in this card." — encode it, do not re-open.

The same review's refinements of the inherited decision, in the record's words (FZ `:40-42`), and the decisions it inherits:

> - "**"Under a new secret" is the default, not a requirement.**"
> - "**The "fixed set" is a declared initial distribution — possibly empty — not a protocol object.**"
> - "**"No membership control" names the missing central function, not an absence of control.**"
> - A Space is born owned or frozen; there is no transition in either direction, and a frozen Space has no head chain (FZ `:36`; WIRE `:30`).
> - "**Partial holding stays an open door.**" and "**Proof of possession stays on the shelf**" (FZ `:30-32`).
> - Discovery (A30 `:78`): no Discover right for the frozen kind; a frozen Space may appear as a receipt-free offer keyed by `(K, R)`; no listing field in the envelope.
> - Successor re-publication (SUC `:171-177`): "every successor reader accepts explicitly"; adopting the door stays open in #36.

### A.1 The publish path — born frozen

- **One creation path, not a transition.** Publishing is its own operation beside `shareCreate`, proposed as `POST /api/frozenPublish` with a source root and the declared holder set (possibly empty). It never takes an existing Space id: an owned Space is published frozen by publishing its content as a new Space (WIRE `:30`).
- **Identity.** `K` is a fresh random key generated by the call; its public key is the publication's `SpaceId`, exactly as an owned v2 Space's (R4C A.1). No `iroh-docs` namespace exists. `K`'s secret is held in rung 4's key store until detach (A.6).
- **Space secret.** Fresh by default (FZ `:40`). Reusing an owned Space's secret is the owner-stated option the review kept open; this story does not ship it (§ O).
- **Snapshot.** The call scans the source root once and builds the manifest from that scan; no watcher is started for a frozen publication at any time. The scan uses today's name policy and path validation, so the page entries obey the same rules an owned v2 Space's do (R4C A.6).
- **Pages and blobs.** Entries, pages and content chunks use rung 4's formats (R4C Task 0) with one key: the **manifest key** encrypts every page, and the word "epoch" is not used for it (FZ `:154`). Each entry carries its content key `KDF(Space secret, plaintext hash)`. Pages and content are byte-plane blobs; `R` is the Merkle root over the page hashes.
- **Envelope and receipts.** The envelope is signed by `K` over the whole body, carries no issuer chain, no device certificate and no listing field (FZ `:85`). For each declared holder the call mints one receipt with `sign_receipt` (`packages/protocol/src/frozen.rs:109`): `holder` is the holder's NodeId (Q6), `rights` is `{Fetch, Read}` when the publisher releases the manifest key to that holder and `{Fetch}` otherwise.
- **The publisher's own holding.** Publication records the publisher as an ordinary holder with serving on (Q5) and a quota equal to the publication's ciphertext size, derived from the storage sections.

**Alternative rejected:** `shareCreate` followed by a "freeze" call on the new Space. It would be a transition, and the kind is a birth property (FZ `:36`, `:117`).

### A.2 The artefact and the bundle verifier (protocol crate)

- **`FrozenEnvelope`.** A new signed artefact in `packages/protocol/src/frozen.rs` with the WIRE convention of its own domain tag over `tag || postcard(body)` (WIRE `:85`). Body: `{version, space K, kind, root R, issued_at}`. The tag string is proposed on the protocol PR and confirmed there, as 3B did for its chain hash. `kind` is a one-value field fixed to frozen; the type is distinct from rung 4's head (Q1).
- **Bundle verification** — once, offline, before a node seeds (FZ `:92-99`):
  1. the envelope signature under `K` (strict verification, as every other artefact site);
  2. every page hash is covered by `R`;
  3. every blob is checked against its hash as it arrives (iroh-blobs verified ranges);
  4. a Read holder decrypts each page under the manifest key and checks it against `R`; a Fetch-only holder stops at step 3.
- After the pass the holder needs no clock, no freshness check and no quorum; nothing newer exists to wait for (FZ `:99`).
- **Piece-granular verification stays possible.** The verifier exposes per-page Merkle membership against `R`, so a later partial holder can verify a piece without the whole (FZ `:229`). No API in this story requires assembling the whole publication to verify one page.

**Alternative rejected:** a rung-4 head with a `final` marker (Q1 (b)).

### A.3 Storage: holdings keyed by `(K, R)`

- **Object kind.** A frozen holding is its own aggregate, not a share row and not an entitlement: a receipt is never stored as an entitlement with `expiry = null` (FZ `:148`). It holds the envelope, the receipt if any, the acceptance record, the manifest key if released (in the key store, never in an event payload), and the mirror root for a Read holder.
- **Events.** Publication, acceptance, release, detach and abandonment are events through `emit_strict`; the projection rebuilds every holding at startup, before the router accepts connections, so the frozen serving rule (A.7) and `HeldPublications` see them from the first request. Event names are proposed on the implementation PR.
- **Two bundles under one `K`.** The holding key is `(K, R)`. A second envelope with the same `K` and a different `R` is a different publication: it gets its own holding if accepted, the node records an equivocation event naming both roots, and the API surfaces it; nothing is merged (FZ `:113`; Q2 caveat). An envelope with the same `(K, R)` and a different `issued_at` is the same publication; the first accepted envelope is kept.
- **API identity.** Every frozen endpoint addresses a publication by `(K, R)`; `sharesList` lists a frozen holding with its kind and both values, so two publications under one `K` never collapse into one row.
- **`HeldPublications`.** The coverage call site reads its map from this projection instead of `none()`. It is keyed by `K` today (`packages/backend/src/protocol/coverage.rs:18`); it becomes keyed by `(K, R)` so it can hold both publications of an equivocating `K`. No request consumes it yet (§ O).

**Alternative rejected:** storing a frozen publication as a share row with a kind column. Every share path — removal, purge, grants, the share index — would have to branch on kind, and the owned lifecycle it carries is the one the decision removed.

### A.4 Holder accept and informed consent

- **Verification first.** Accept runs the A.2 pass; a bundle that fails is refused with the failing step named, and nothing is stored.
- **Consent copy.** Before the record is written the client states plainly, in both locales: this grant never expires; the publisher cannot revoke it; nobody can purge the content; what you hold and serve is bounded only by your own quota (FZ `:138`).
- **The record.** `{receipt_id, accepted_at, quota_bytes, serving}`, local and signed by nobody else. A bearer holder with no receipt writes the same record bound to `(K, R)` directly (FZ `:138`). `serving` has no default: the accept call requires the holder to state it.
- **Quota.** Full holding is the only shape this story ships (partial holding is § O), so accept refuses a quota below the publication's ciphertext size and says why. The check lives in accept, not in the record format, so a later partial-holding door changes the check and nothing stored (FZ `:230`).
- **Abandon.** A holder abandons through ordinary per-Space removal: the record is dropped and the bytes follow today's reclaim rules; nothing is announced (FZ `:138`; SPACE-007).
- **What a Read holder materialises.** The decrypted snapshot goes to the holder's mirror root through the reconciler input rung 4 defines (R4C A.6), once; there is no head to poll. A Fetch-only holder materialises nothing and keeps ciphertext only.

### A.5 Key release and delivery

- **The bundle.** A reader's release is `{receipt, manifest key}`; the manifest's entries carry every content key (FZ `:154`). The Space secret is never in it (Q3).
- **Holder-bound session.** The manifest key travels only over an authenticated QUIC session to the holder's NodeId, the K1 analogue (FZ `:152`); a Fetch-only holder's delivery carries no key material.
- **Delivery channel** — Open question 1. Provisional branch: a frozen claim on the existing entitlement-claim transport (`packages/backend/src/protocol/entitlement_claim.rs`), where a release token handed to each declared holder admits one claim that returns `{envelope, receipt, manifest key if Read, the publisher's address}`; the claim creates no entitlement projection and no grant, and the token follows the existing invite lifetime and `max_uses` rules (`specs/authorization.md:132`) with no new constant.
- **Minted receipts outlive `K`.** Receipts are signed at publication, so deliveries still pending at detach complete after `K` is gone; only minting new receipts needs `K`.
- **Bearer hand-over.** Any holder may hand `{envelope, manifest key if it holds one, its own address}` onward through the same channel, minus a receipt. The recipient holds, reads and serves like any other holder and stays outside the coverage exchange (FZ `:152`; Q2 consequence).

**Alternative rejected:** releasing the manifest key on the byte plane or in the envelope. The byte plane carries no capability (WIRE `:16`), and an envelope carrying a key would make every seed a reader.

### A.6 Detach

- **Trigger** — Open question 2. Provisional branch: an explicit owner action, proposed as `POST /api/frozenDetach`; until it runs, the publisher may mint receipts for further holders while `K` survives (FZ `:144`), and the UI shows the publication as not detached.
- **What detach does, in one `emit_strict` batch:** deletes `K`'s secret from the key store (Q2); drops the owner-side publication state (pending mint inputs, the publish form's holder list); records the detach event. It leaves the publisher's holding — envelope, receipts already minted, the manifest key, the bytes and serving on — untouched, because the publisher is now an ordinary serving holder (Q5), silently.
- **No watcher, no read-sync.** A frozen publication never registers either (A.1), and detach asserts it: after detach and a restart the node holds no watcher and no read-sync task for `(K, R)` and no `K` in the key store.
- **Local only.** Nothing is announced; there is no authority channel left (FZ `:244`).
- **The Space secret** — Open question 3. Provisional branch: kept in the key store.
- **Way out.** A publisher that wants its copy gone removes the publication like any other Space (Q5; SPACE-004).

### A.7 Read-only serving on the byte plane

**The rule.** A fetch of a hash referenced by at least one frozen holding on this node, and by no v1 Space on this node, is served when this node holds the bytes, its serving switch is on for a holding referencing the hash, and its local policy allows — quota, per-NodeId rate limits, a local refusal list. No receipt is presented and no grant is consulted (FZ `:183-185`; WIRE `:16`). A local refusal writes no entry anywhere and revokes nothing.

**Why it goes authoritative ahead of the owned cutover.** The issue leaves this to the Canvas. The rung-3a reason for keeping the owned rule in shadow — "Before signed heads, "the newest head" is not anyone's attested state" (A3A `:244`) — has no subject here: the frozen rule consults no head and no deny list. The bytes are ciphertext under per-publication keys, the property rung 4 used to make R6 authoritative for v2 hashes (R4C Owner answers 7 `:502`). And serving stays independent of control-plane liveness, which A3A `:244` requires.

- Hashes any v1 Space on this node references keep the projected-grant gate, and the 3b shadow keeps running for them. Hashes referenced only by owned v2 Spaces follow rung 4's rule. The frozen rule never widens a v1 decision.
- The share index learns frozen hashes from the storage sections of the pages the node holds, as rung 4 does for v2 (R4C A.7).
- **Serving switch.** The acceptance record's `serving` is the switch (A.4), changeable at any time; the publisher's is on (Q5).
- **Store copies** — Open question 5 decides what a Read holder that serves keeps on disk. Provisional branch: rung 4's serving-on behaviour (the store copy stays beside the materialised plaintext).

**Alternative rejected:** keep frozen hashes behind the projected-grant gate until the owned cutover. No grant exists for a frozen holder, so only nodes nobody fetches from could serve, and the story's verification (a third peer fetches after the publisher detaches) could not pass.

### A.8 Mutation refused before disk

A frozen Space never changes (`idea/write.md:7`). Every path that could change one is refused before any byte reaches disk:

- **Watcher.** Never started for a frozen publication; a direct `start_watcher` call for one is refused (`packages/backend/src/fs/watcher.rs:476`).
- **Invites.** An invite with Write for a frozen publication is refused with an explicit error (`packages/backend/src/services/share_service/invites.rs:125`).
- **Re-share write forward.** A write op naming a frozen publication is refused before `process` stages anything (`packages/backend/src/protocol/reshare_write.rs:171`).
- **Conflict resolution and any API that writes into a Space.** Refused for a frozen publication; the endpoints that only change local materialisation (`shareFreePath`, `shareRestorePath`) stay allowed, because they change the holder's disk, not the publication.
- **Space ALPN.** No request variant is appended by this story, so nothing can submit a change there; a frozen proof stays refused at dispatch (`packages/backend/src/protocol/space.rs:80`).
- **Local edits in a Read holder's mirror** never travel: no watcher exists to publish them, and the mirror conflict rule of `specs/space-identity.md` § "Local Mirror File Conflict Rule" applies to re-materialisation.

### A.9 Coverage — the easier start and the sole-holder alert

- **Piece.** One blob: a page or a content blob. Range granularity belongs to the partial-holding and proof-of-possession doors (FZ `:229-232`).
- **The count.** For each piece of a publication it holds, a node counts distinct reachable serving holders: itself when it holds the piece with serving on, plus each peer that served this node that piece and is currently reachable by the fetch path's own state (FZ `:221`). Reachability reuses the provider state the fetch path already keeps — a parked provider (SYNC-009) counts as unreachable — and introduces no new window in the provisional branch (Open question 4).
- **The alert.** Fires when any piece's count drops to one, as the issue's acceptance criterion fixes. The full-copy threshold below which the second condition fires is measured by the controlled-abandonment test and ships disabled until then (FZ `:199`; Open question 4).
- **The blind spot, named.** A node sees only its own view; a serving holder it never fetched from is not counted. The report says so beside the number, and nothing in the product says "safely backed up" (FZ `:203`, `:221`).
- **Surface.** The counts and the alert appear in the frozen holding's sync status (`GET /api/shareSyncProgress`, `specs/sync-reconciliation.md` § "Sync Progress Reporting") and in the web client's Space view.
- **Growth.** State is `piece count × known serving peers` per publication; the piece count is fixed at publication and peers are bounded by the provider state that already exists.

### A.10 Spec promotion — sections, not IDs

No ID is minted by this Canvas. Each statement is minted from the owning section's next free ID when its implementation lands, bound to the named test, and `node scripts/check-invariants.mjs --write` runs in the same commit.

| Owning section (new or existing)                         | Statement                                                                                                                                                                                                                         | Bound test (implementation target)                                                                    |
| -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `specs/space-identity.md` — new § "Frozen Space"         | A frozen Space is born by its own publish path; it has a random `K`, no `iroh-docs` document, an envelope signed by `K` with no listing field, and one receipt per declared holder, the declared set possibly empty.              | `publish_with_an_empty_holder_set`, `publish_mints_one_receipt_per_declared_holder`                   |
| `specs/space-identity.md` § "Frozen Space"               | A frozen holding is keyed by `(K, R)`; a second envelope under the same `K` with another root is a different publication, recorded as equivocation and never merged.                                                              | `second_bundle_under_the_same_k_is_a_different_publication`                                           |
| `specs/space-identity.md` § "Frozen Space"               | After detach the publisher holds no `K`, runs no watcher or read-sync for the publication, and serves it as an ordinary holder; the state survives a restart.                                                                     | `detached_publisher_holds_no_k_and_still_serves_after_restart`                                        |
| `specs/sync-reconciliation.md` — new § "Frozen Holdings" | Accept verifies the bundle offline once and writes a local acceptance record after the consent copy; a bearer holder without a receipt reads and serves.                                                                          | `accept_refuses_a_bundle_that_fails_verification`, `bearer_holder_without_a_receipt_reads_and_serves` |
| `specs/sync-reconciliation.md` § "Frozen Holdings"       | Every write path is refused for a frozen publication before any byte reaches disk.                                                                                                                                                | `every_mutation_path_is_refused_before_disk`                                                          |
| `specs/sync-reconciliation.md` § "Frozen Holdings"       | A holder reports a per-piece count of reachable serving holders over itself and the peers it fetched from, and raises the sole-holder alert at a count of one.                                                                    | `sole_holder_alert_fires_at_a_count_of_one`, `controlled_abandonment_steps_the_count_down`            |
| `specs/authorization.md` — new § "Frozen Serving"        | A hash referenced only by frozen holdings on this node is served when held, serving is on and local policy allows; no receipt is presented and no grant is consulted. Hashes a v1 Space references keep the projected-grant gate. | `frozen_hash_is_served_without_a_grant`, `frozen_rule_never_widens_a_v1_hash`                         |
| `specs/authorization.md` § "Frozen Serving"              | A Fetch-only holder receives no key material; a Read holder receives the manifest key and never the Space secret.                                                                                                                 | `fetch_only_frozen_holder_receives_no_key_material`, `frozen_release_never_carries_the_space_secret`  |

- `packages/protocol/WIRE.md` gains § Frozen envelope, the bundle verification order and the delivery shape in the protocol PR (Task 0), not in this Canvas.
- AUTH-048 is unchanged: no request presents a receipt in this story.

---

## S — Steps / Tasks

Ordered by dependency. Task 0 needs rung 4's Task 0 merged (page and chunk formats, cryptography family); Tasks 1–7 need rung 4 merged. Where an open question is unanswered, the task implements the named provisional branch.

### Task 0 — Protocol PR: the envelope and the bundle verifier

- **Files:** `packages/protocol/src/frozen.rs` (or a `frozen` submodule), `packages/protocol/WIRE.md`, `packages/protocol/tests/`.
- **Shape:** A.2 — `FrozenEnvelope` with its own domain tag, `sign_envelope`, `verify_envelope`, per-page Merkle membership against `R`, and the bundle verification order; the delivery payload shape from Open question 1's branch. WIRE gains § Frozen envelope.
- **Tests:** `envelope_signature_verifies_under_k`, `envelope_signed_by_another_key_is_refused`, `envelope_tag_differs_from_receipt_tag`, `page_membership_verifies_against_r`, `page_outside_r_is_refused`, `envelope_has_no_listing_field`, `every_envelope_field_is_bounded_before_allocation`.
- **Completion:** `cargo test -p kinhive-protocol` is green.

### Task 1 — Publish

- **Files:** a frozen service module under `packages/backend/src/services/`, its reducer under `packages/backend/src/domain/`, `packages/backend/src/routes.rs` and the handlers (`frozenPublish`), the key store from rung 4, the OpenAPI artefacts (handler attribute, `paths(...)`, `components(schemas(...))`, then the regenerated OpenAPI JSON, type and zod artefacts).
- **Shape:** A.1 and A.3: one scan, pages and blobs under the manifest key, envelope, receipts, the publisher's own holding, events.
- **Tests:** `publish_with_an_empty_holder_set`, `publish_mints_one_receipt_per_declared_holder`, `publish_starts_no_watcher`, `publish_creates_no_docs_namespace`, `receipt_rights_follow_the_release`.
- **Completion:** a publication exists end to end and survives a restart.

### Task 2 — Storage, equivocation and accept

- **Files:** the frozen reducer and projection, `packages/backend/src/protocol/coverage.rs` (`HeldPublications` from the projection, keyed by `(K, R)`), the accept handler (`frozenAccept`), the `sharesList` projection.
- **Shape:** A.3 and A.4.
- **Tests:** `second_bundle_under_the_same_k_is_a_different_publication`, `same_k_and_root_with_another_issued_at_is_the_same_publication`, `accept_refuses_a_bundle_that_fails_verification`, `accept_requires_an_explicit_serving_choice`, `accept_refuses_a_quota_below_the_publication_size`, `held_publications_admits_a_receipt_for_a_held_publication`, `holdings_are_restored_after_restart`.
- **Completion:** two nodes hold the same publication with independent acceptance records.

### Task 3 — Release and bearer hand-over

- **Files:** `packages/backend/src/protocol/entitlement_claim.rs` (the provisional branch of Open question 1), the frozen service.
- **Shape:** A.5.
- **Tests:** `declared_reader_receives_the_manifest_key_over_its_session`, `fetch_only_frozen_holder_receives_no_key_material`, `frozen_release_never_carries_the_space_secret`, `frozen_claim_creates_no_entitlement_or_grant`, `pending_release_completes_after_detach`, `bearer_holder_without_a_receipt_reads_and_serves`.
- **Completion:** a declared reader, a declared Fetch-only holder and a bearer reader each reach their holding.

### Task 4 — Detach

- **Files:** the frozen service, the handler (`frozenDetach`), `packages/backend/src/fs/watcher.rs` and `packages/backend/src/services/share_service/sync_registration.rs` (refusals for a frozen id).
- **Shape:** A.6.
- **Tests:** `detached_publisher_holds_no_k_and_still_serves_after_restart`, `detach_announces_nothing`, `no_receipt_can_be_minted_after_detach`, `removal_after_detach_follows_space_004`.
- **Completion:** acceptance criterion 3 of #41 holds in a restart test.

### Task 5 — The frozen serving rule

- **Files:** `packages/backend/src/protocol/blob_auth.rs`, `packages/backend/src/services/share_service/sync_registration.rs` (share index from storage sections), the serving switch.
- **Shape:** A.7.
- **Tests:** `frozen_hash_is_served_without_a_grant`, `frozen_hash_is_refused_when_serving_is_off`, `frozen_rule_never_widens_a_v1_hash`, `local_refusal_writes_no_entry`, `third_peer_fetches_after_the_publisher_detaches` (three-peer harness).
- **Completion:** the story's manual verification path (publish, detach, restart, fetch from a third peer) passes as an integration test.

### Task 6 — Mutation refusal

- **Files:** `packages/backend/src/services/share_service/invites.rs`, `packages/backend/src/protocol/reshare_write.rs`, `packages/backend/src/fs/watcher.rs`, the conflict-resolution handlers.
- **Shape:** A.8.
- **Tests:** `every_mutation_path_is_refused_before_disk` (a `TempDir` integration test that drives each path and asserts the publication's pages, blobs and mirror are byte-identical afterwards), `write_invite_for_a_frozen_publication_is_refused`, `reshare_write_for_a_frozen_publication_is_refused`.
- **Completion:** acceptance criterion 5 of #41 holds.

### Task 7 — Coverage and the sole-holder alert

- **Files:** a coverage module beside the frozen service, the sync-progress projection, `packages/web/src/client` (the Space view), `packages/web/src/client/i18n/en.mts`, `packages/web/src/client/i18n/pl.mts`.
- **Shape:** A.9, plus the accept consent copy and the publish and detach actions in the web client.
- **Tests:** `sole_holder_alert_fires_at_a_count_of_one`, `controlled_abandonment_steps_the_count_down` (holders abandon one by one; the count and the alert are asserted at each step and the measured series is printed for Open question 4), `parked_provider_is_not_counted`, `report_names_the_blind_spot`; web unit tests for the consent copy in both locales.
- **Completion:** acceptance criterion 6 of #41 holds and the abandonment series is recorded on #41.

### Task 8 — Spec sections and gates

- **Files:** `specs/space-identity.md`, `specs/sync-reconciliation.md`, `specs/authorization.md`, `specs/invariants.md` (generated).
- **Shape:** A.10, all in one commit with the regenerated index.
- **Completion:** every statement names a bound test, and `pnpm check:spec-links` passes.

### Cross-check

| Requirement         | Tasks | Proving tests                                                                                        |
| ------------------- | ----- | ---------------------------------------------------------------------------------------------------- |
| R1 publish          | 0, 1  | `envelope_signature_verifies_under_k`, `publish_with_an_empty_holder_set`                            |
| R2 storage          | 2     | `second_bundle_under_the_same_k_is_a_different_publication`, `holdings_are_restored_after_restart`   |
| R3 accept           | 2     | `accept_refuses_a_bundle_that_fails_verification`, `accept_requires_an_explicit_serving_choice`      |
| R4 release          | 3     | `fetch_only_frozen_holder_receives_no_key_material`, `frozen_release_never_carries_the_space_secret` |
| R5 detach           | 4     | `detached_publisher_holds_no_k_and_still_serves_after_restart`                                       |
| R6 serving          | 5     | `frozen_hash_is_served_without_a_grant`, `third_peer_fetches_after_the_publisher_detaches`           |
| R7 mutation refused | 6     | `every_mutation_path_is_refused_before_disk`                                                         |
| R8 coverage         | 7     | `sole_holder_alert_fires_at_a_count_of_one`, `controlled_abandonment_steps_the_count_down`           |
| R9 spec             | 8     | `pnpm check:spec-links`, `check-invariants` freshness                                                |

| #41 acceptance criterion                        | Task | Test                                                                                       |
| ----------------------------------------------- | ---- | ------------------------------------------------------------------------------------------ |
| AC1 empty and non-empty set, `(K, R)` binding   | 1    | `publish_with_an_empty_holder_set`, `publish_mints_one_receipt_per_declared_holder`        |
| AC2 second bundle never merged                  | 2    | `second_bundle_under_the_same_k_is_a_different_publication`                                |
| AC3 detach, restart, no watcher, no `K`, serves | 4    | `detached_publisher_holds_no_k_and_still_serves_after_restart`                             |
| AC4 bearer holder reads and serves              | 3    | `bearer_holder_without_a_receipt_reads_and_serves`                                         |
| AC5 mutation refused before any write           | 6    | `every_mutation_path_is_refused_before_disk`                                               |
| AC6 alert at a count of one, threshold measured | 7    | `sole_holder_alert_fires_at_a_count_of_one`, `controlled_abandonment_steps_the_count_down` |
| AC7 `specs/` statements with bound tests        | 8    | `pnpm check:spec-links`                                                                    |

### Idea-layer rows this story touches

| MAP row | What this story makes true                                       | What stays with another card                             |
| ------- | ---------------------------------------------------------------- | -------------------------------------------------------- |
| P6      | A Space is born frozen by its own path and keeps that shape.     | —                                                        |
| B12     | A frozen publication keeps serving after the publisher detaches. | —                                                        |
| A1      | —                                                                | Successor re-publication and inherited readership (#36). |

---

## O — Out of Scope

Each item names where it belongs.

- **The receipt-gated coverage exchange (FRZ-2):** the report request, its format, interval and window, and the union view. The issue scopes it out and names rung 3b; 3B `:270` and `:433` name this story. No card owns it today, and the PR body asks the owner to file one.
- **Successor re-publication (#36).** Explicit acceptance is settled (SUC `:171-177`); the door's adoption is open.
- **Frozen catalog offers (#23).** The receipt-free offer keyed by `(K, R)` (A30 `:78`).
- **Publishing under an owned Space's secret.** The review keeps it as the publisher's option (FZ `:40`); this story ships the fresh-secret default only. No card exists; the PR body names it.
- **Partial holding, piece-granular serving below a full copy, and proof of possession (#564 in the private archive).** Kept implementable by A.2 and A.4.
- **Public listing and provider records** for frozen Spaces: the public flip (A30 `:78`).
- **Per-Space holder keys (L1):** land for every Space kind together (Q6).
- **Provider persistence across restarts for owned Spaces (#20).** The frozen holding is persisted by A.3; #20's owned-Space problem is unchanged.
- **Byte-plane cutover for v1 hashes.** The 3b cutover card, unchanged.

---

## N — Norms

- Follow `spdd/template/backend-norms.md`, `spdd/template/frontend-norms.md`, `.github/instructions/backend.instructions.md` and `.github/instructions/services.instructions.md`.
- Event sourcing: publication, acceptance, release, detach, abandonment and equivocation go through `emit_strict`, pure reducers and projections. Secret bytes (`K`, the Space secret, the manifest key) never enter an event payload.
- The protocol crate imports no axum, rusqlite, iroh-docs, iroh-blobs or app domain type.
- Cryptography uses only the family rung 4 fixed (R4C Owner answers 1); every signature check is strict.
- Every retry or poll delay draws its wait through `crate::backoff`.
- A new route is registered in all three OpenAPI places and the generated artefacts are regenerated.
- UI strings exist in `en` and `pl`; the consent copy says what the grant cannot do, never "backed up".
- Code comments describe current behaviour, not story history.
- Commits carry `SPDD: full`, `Story: #41` and `Instructions-Read:` trailers and never use `--no-verify`.

---

## S — Safeguards / Verification

### Safeguards

- No v1 or owned v2 path changes behaviour.
- No frozen publication creates an `iroh-docs` namespace, starts a watcher or registers read-sync.
- No receipt is presented on the byte plane, and no request variant is appended to `SpaceRequest`.
- No key material reaches a Fetch-only holder; the Space secret reaches no holder.
- No frozen object is stored as an entitlement or a grant.
- No deny list, epoch, head, term or purge path is added to the frozen kind.
- No constant is introduced that this Canvas or an owner answer does not name: the full-copy threshold, any reachability window and any delivery-token lifetime beyond today's invite rules come from the answers or a measurement.
- No spec ID is minted before its test exists.

### Verification

| Command                                                                  | Evidence                                                                |
| ------------------------------------------------------------------------ | ----------------------------------------------------------------------- |
| `cargo fmt --manifest-path packages/backend/Cargo.toml --all --check`    | Clean                                                                   |
| `cargo clippy --workspace --tests -- -D warnings`                        | Clean                                                                   |
| `cargo test -p kinhive-protocol`                                         | Task 0 crate tests                                                      |
| `pnpm test:backend`                                                      | Tasks 1–7 backend tests                                                 |
| `pnpm test:frontend`                                                     | Task 7 web tests                                                        |
| `node scripts/check-invariants.mjs --write` then `pnpm check:spec-links` | Index fresh, every new statement bound                                  |
| Publish, detach, restart, fetch from a third peer                        | The third peer's fetch log and the SHA, recorded on #41 (`verify:peer`) |
| Controlled abandonment                                                   | The measured count series, recorded on #41 for Open question 4          |

---

## Open questions

Each question names what it blocks, the options with their costs, the recommendation and the provisional branch the tasks implement.

1. **The delivery channel for release and bearer hand-over (blocks Task 0's delivery shape and Task 3).** The record says the declared set receives its receipt and key "by direct release rather than through a link" (FZ `:152`) and names no transport.
   - (a) A frozen claim on the existing entitlement-claim transport: the publisher hands each declared holder a release token; the holder's node claims over an authenticated session and receives `{envelope, receipt, manifest key if Read, publisher address}`. Cost: the token is a link-shaped object, so the Canvas forbids any listing wish in it; the claim path must create no entitlement state.
   - (b) Publisher push on a new delivery ALPN: the publisher dials each declared holder, whose node keeps the delivery pending until its user accepts. Cost: a new ALPN, and a holder offline at publication receives nothing until the publisher retries.
   - (c) An exported bundle file handed out of band. Cost: no holder-bound session, so the manifest key travels as a file; acceptable only because frozen keys are bearer material after publication.
   - Recommendation: (a) — it reuses an authenticated, holder-bound session that already exists and needs no new ALPN.
   - Provisional branch: (a).
2. **When detach runs (blocks Task 4).**
   - (a) An explicit owner action; `K` stays in the key store until then, and further receipts can be minted meanwhile. Cost: `K` lives on disk for as long as the publisher waits.
   - (b) Automatically at the end of publication: `K` exists only for the publish call. Cost: a holder added after publication can never receive a receipt and joins outside the coverage exchange.
   - Recommendation: (a), with the not-detached state visible in the UI.
   - Provisional branch: (a).
3. **The publisher's own copy of the Space secret at detach (blocks Task 4).** FZ `:262` leaves it to the detach; Q2 settles `K` only.
   - (a) Keep it in the key store. Cost: one node outside the read set keeps the re-derivation residue (R5); that node held the plaintext source anyway.
   - (b) Destroy it with `K`. Cost: irreversible, and it forecloses the publisher's own same-secret successor, the only path to ciphertext dedup across re-publications (SUC `:88`) — a door #36 has not decided.
   - Recommendation: (a), because destruction cannot be undone and #36 is open.
   - Provisional branch: (a).
4. **The full-copy threshold and the reachability window of the count (blocks Task 7's second alert condition).** The record says the threshold is "to be measured, not guessed" (FZ `:199`).
   - (a) Ship the count-of-one alert only; run the controlled-abandonment test, record the series on #41, and set the threshold and any window from it; reachability reuses today's provider state (SYNC-009) with no new window.
   - (b) Ship provisional constants now and re-measure later. Cost: a number no measurement supports reaches users as a warning level.
   - Recommendation: (a).
   - Provisional branch: (a); the second condition ships disabled.
5. **What a serving Read holder keeps on disk (blocks Task 5's store behaviour for readers).** The owner treats a served file that costs about twice its size as a blocker. Under rung 4's serving-on behaviour (R4C A.7 `:231`) a serving reader keeps the ciphertext store copy beside its plaintext — and the publisher serves by default (Q5), so every publication starts at two copies on the publisher's disk.
   - (a) Inherit rung 4's behaviour. Cost: two copies on every serving reader, the publisher included.
   - (b) Serve ciphertext regenerated on demand from the plaintext: keyed-convergent encryption is deterministic, so a serving reader keeps the plaintext plus the BLAKE3 verification data and re-encrypts a requested range. Cost: a custom serving path beside iroh-blobs' store, unmeasured; a plaintext change on disk must stop serving the old hash.
   - (c) The publisher keeps ciphertext only and serves as a Fetch-shape holder, leaving the source files as the user's own. Cost: still two copies on the publisher's disk, because the source files stay.
   - Recommendation: (b), spiked before Task 5 and decided for both Space kinds together, since rung 4's owned v2 serving has the same shape. A Fetch-only holder already keeps one copy (ciphertext only) under every option.
   - Provisional branch: (a) in tests only; the implementation PR does not leave draft until this is answered.
