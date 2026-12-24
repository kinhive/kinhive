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

This Canvas specifies the frozen Space kind: one creation path that publishes a Space frozen, the holder's accept, the publisher-side detach, read-only serving, refusal of every mutation, and the easier-start coverage count with its sole-holder alert. It is increment I5 of the conformance map (MAP `:172`), whose prerequisite is I1 — rung 4, which is merged. The Canvas is normative for the frozen implementation, not for today's code: current behaviour is cited as evidence that a gap exists.

**Path convention.** Every citation was checked at `dd23224c5c9f66453567ad96485623b52b0fcca2` (origin/main). Paths are repo-relative. Short labels:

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

- **Rung 3a — the frozen receipt and its verifier** (commit `9576fbff`). `FrozenReceiptBody` carries `version`, `space`, `root`, `holder`, `rights`, `receipt_id` and `issued_at` (`packages/protocol/src/frozen.rs:67`); `sign_receipt` refuses a signer that is not `K` (`packages/protocol/src/frozen.rs:109`); `verify_receipt` checks the version, the `(K, R)` binding and the signature under `K`, and nothing else (`packages/protocol/src/frozen.rs:173`). `ReceiptRights` accepts only `{Fetch}` and `{Fetch, Read}` (`packages/protocol/src/rights.rs:158`; WIRE `:253`). WIRE § Frozen receipt is written (WIRE `:222-239`).
- **Rung 3b — the admission predicate and its call site** (commit `20c659b1`). `admit_coverage` is the only consumer of a receipt (`packages/protocol/src/frozen.rs:134`); the backend call site holds a `HeldPublications` map keyed by `K` that is always empty today (`packages/backend/src/protocol/coverage.rs:5`, `packages/backend/src/protocol/coverage.rs:46`). The Space ALPN refuses a frozen proof at dispatch (`packages/backend/src/protocol/space.rs:153`). AUTH-048 binds the predicate (`specs/authorization.md:329`).
- **The vocabulary.** CORE / OWNED / FROZEN profiles and "a Space is born owned or frozen; nothing converts in place" (WIRE `:24-30`); the byte plane carries no capability and, for a frozen Space, "the decision is local policy alone" (WIRE `:16`); a frozen Space may appear as a receipt-free offer keyed by `(K, R)` (WIRE `:257`, A30 `:78`).

### The prerequisite that landed last — rung 4 (#27; PRs #87, #107, #108)

This Canvas reuses the owned v2 engine instead of building a second one. What it builds on, as merged:

| Reused piece                                                           | Where it is                                                                                                                          | What the frozen kind does with it                                         |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- |
| Page: plaintext storage section, meaning section under AES-256-GCM-SIV | `build_snapshot_pages`, `encrypt_page`, `decrypt_page` (`packages/protocol/src/page.rs`); WIRE § "Manifest pages and snapshot index" | Unchanged format, one key (A.1)                                           |
| Snapshot index and its hash                                            | `SnapshotIndex`, `snapshot_root`, `decode_snapshot_index` (`packages/protocol/src/page.rs`)                                          | `R` is this hash (A.1)                                                    |
| Content chunks and content keys                                        | `ContentSealer`, `ContentReader`, `content_key` (`packages/protocol/src/key.rs`); WIRE § "Content chunk framing"                     | Unchanged                                                                 |
| Key store                                                              | `KeyStore` (`packages/backend/src/services/space_v2/key_store.rs`)                                                                   | A record of its own, because the owned record cannot lose `K` alone (A.6) |
| Holder materialisation through the shared reconciler                   | `packages/backend/src/services/space_v2/materialize.rs`, `packages/backend/src/services/space_v2/holder.rs` (SYNC-026)               | The same input, once (A.4)                                                |
| Byte-plane decision per hash population                                | `authorize_blob_access_v2` (`packages/backend/src/protocol/blob_auth.rs:379`)                                                        | One more population (A.7)                                                 |
| Reclamation live set                                                   | `plan` (`packages/backend/src/services/blob_reclaim.rs:197`)                                                                         | One more source of references (A.3)                                       |

What rung 4 does not provide, so nothing here may assume it:

- **The holder's share index is not rebuilt at startup.** `rebuild_owner_runtime` restores owned Spaces only (`packages/backend/src/services/space_v2/manifest.rs:143`); a v2 holder registers its hashes again on its next sync. A frozen holding has no next sync, so this story restores its own index (A.3).
- Remote writes and Write grants (#648), `K` under a seed-derived root and the recovery kit (#649), and the serving-toggle offer flow and UI (#606).
- An inbound rate limiter on any surface: #29, deferred by the owner.

The issue's `## Depends on` names #27.

### What the Space path is today

- **Creation.** `create_share` creates an `iroh-docs` document and, with a root, starts bidirectional sync (`packages/backend/src/services/share_service/lifecycle.rs:34`; `specs/space-identity.md` § "Space Creation"). There is no frozen creation path and no frozen object in the backend (MAP `:65`, `:132`).
- **Live machinery.** The v1 watcher starts per Space (`packages/backend/src/fs/watcher.rs:595`) and stops per Space (`packages/backend/src/fs/watcher.rs:869`); an owned v2 Space has its own (`packages/backend/src/services/space_v2/watcher.rs:45`), restored at startup (`packages/backend/src/services/space_v2/watcher.rs:99`); read-sync and bidirectional sync start in `packages/backend/src/services/share_service/sync_registration.rs:112` and `packages/backend/src/services/share_service/sync_registration.rs:183`; the mirror loop is `sync_read_mirror_once` (`packages/backend/src/services/share_service/mirror_sync.rs:56`).
- **Removal.** `remove_share` (`packages/backend/src/services/share_service/lifecycle.rs:140`) is local, persists across restart and reclaims blobs (SPACE-004 `specs/space-identity.md:98`, SPACE-007 `specs/space-identity.md:114`, SPACE-009 `specs/space-identity.md:118`).
- **Byte plane.** `authorize_blob_access_v2` decides per hash population (`packages/backend/src/protocol/blob_auth.rs:379`): a hash any v1 Space references needs a projected grant (AUTH-007 `specs/authorization.md:59`), a hash only owned v2 Spaces reference follows the serving toggle and the deny register, and an unknown hash is denied. A frozen hash is unknown or, once indexed, falls to the v1 branch, so a frozen holder could fetch nothing (FZ `:189`).
- **Transport gate.** `AuthHook` decides at the handshake, before any hash is named. Open mode, the default, accepts every peer; Strict mode rejects a peer that is not whitelisted or has no active grant (`packages/backend/src/protocol/auth.rs:245`).
- **Write paths.** A Write invite shares the document with `ShareMode::Write` (`packages/backend/src/services/share_service/invites.rs:135`), and an owned v2 Space already refuses one (`packages/backend/src/services/share_service/invites.rs:114`); the re-share write-forward ALPN applies a downstream write (`packages/backend/src/protocol/reshare_write.rs:171`; mounted in `packages/backend/src/startup.rs:315` beside the Space ALPN); the watcher publishes local changes of an owned root.
- **Observability.** `GET /api/shareSyncProgress` (`packages/backend/src/routes.rs:221`) and `GET /api/contentProviders` (`packages/backend/src/routes.rs:203`); provider state, demotion and parking follow `specs/sync-reconciliation.md` § "Content Provider Registry" and § "Multi-Source Download", and live in memory only (`packages/backend/src/store/content_provider_registry.rs:20`), so a restart forgets every peer.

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
- **Snapshot.** The call scans the source root once and builds the manifest from that scan; no watcher is started for a frozen publication at any time. A file that changes while it is hashed fails the publication, as it fails sequencing on an owned v2 Space: nothing would ever correct it. The scan uses today's name policy and path validation, so the page entries obey the same rules an owned v2 Space's do (R4C A.6).
- **Pages and blobs.** Entries, pages, the snapshot index and content chunks use rung 4's formats with one key: the **manifest key** encrypts every page, and the word "epoch" is not used for it (FZ `:154`). Each entry carries its content key `content_key(Space secret, plaintext hash)`. The index, the pages and the content are byte-plane blobs.
- **What `R` is.** `R` is the BLAKE3 hash of the encoded snapshot index blob, `snapshot_root`, exactly what an owned head's `root` carries (WIRE `:167`). It is not the bare Merkle root: that value addresses no blob, so a holder given only the envelope could find neither the index nor a page. The index lists every page hash and carries the Merkle root over them, and `decode_snapshot_index` refuses an index whose Merkle root does not match its list, so `R` still commits to the Merkle root FZ `:86` names. A holder that has the envelope fetches `R`, then the pages it lists, then the content the storage sections list; nothing else has to be delivered.
- **Fields the owned kind counts with.** The shared formats carry `key_epoch` in the index and `version_seq` in each entry. A frozen publication writes both as zero and contains no tombstone; the verifier refuses anything else, so an owned snapshot cannot be passed off as a frozen one.
- **Size limit.** The index bound of 2 048 pages (`MAX_PAGES`, `packages/protocol/src/page.rs:60`) bounds a publication. A root that exceeds it is refused before `K` signs anything.
- **Order of the call.** The blobs are stored first, which fixes `R`; then the key record for `(K, R)` is written; then one `emit_strict` batch records the publication and the publisher's holding. Receipts and release tokens leave the node only after that batch. A crash before the batch leaves blobs and at most a key record that no publication names: startup deletes that key record, and nothing signed under its `K` ever left the node.
- **Envelope and receipts.** The envelope is signed by `K` over the whole body, carries no issuer chain, no device certificate and no listing field (FZ `:85`). For each declared holder the call mints one receipt with `sign_receipt` (`packages/protocol/src/frozen.rs:109`): `holder` is the holder's NodeId (Q6), `rights` is `{Fetch, Read}` when the publisher releases the manifest key to that holder and `{Fetch}` otherwise.
- **The publisher's own holding.** Publication records the publisher as an ordinary holder with serving on (Q5) and a quota equal to the publication's ciphertext size, derived from the storage sections.

**Alternative rejected:** `shareCreate` followed by a "freeze" call on the new Space. It would be a transition, and the kind is a birth property (FZ `:36`, `:117`).

### A.2 The artefact and the bundle verifier (protocol crate)

- **`FrozenEnvelope`.** A new signed artefact in `packages/protocol/src/frozen.rs` with the WIRE convention of its own domain tag over `tag || postcard(body)` (WIRE `:91`). Body: `{version, space K, kind, root R, issued_at}`. The tag string is proposed on the protocol PR and confirmed there, as 3B did for its chain hash. `kind` is a one-value field fixed to frozen; the type is distinct from rung 4's head (Q1).
- **Bundle verification** — once, offline, before a node seeds (FZ `:92-99`):
  1. the envelope signature under `K` (strict verification, as every other artefact site);
  2. the index blob hashes to `R`, decodes, matches its own Merkle root, and carries the frozen field values (A.1);
  3. every page blob hashes to the page hash the index lists, and every content blob to the hash a storage section lists (iroh-blobs verified ranges);
  4. a Read holder decrypts each page under the manifest key, refuses a tombstone or a non-zero `version_seq`, and checks that the page's storage section names exactly the ciphertexts its entries reference; a Fetch-only holder stops at step 3.
- **Why step 4 compares the two sections.** A Fetch-only holder keeps what the storage section lists and a reader needs what the entries reference. A publisher that signs pages where they differ would leave every Fetch-only copy silently incomplete, and no later version could repair it.
- After the pass the holder needs no clock, no freshness check and no quorum; nothing newer exists to wait for (FZ `:99`).
- **Piece-granular verification stays possible.** A partial holder verifies a piece from the index alone (at most 128 KiB): the index hashes to `R` and lists the page, and the page lists the content blob (FZ `:229`). No API in this story requires assembling the whole publication to verify one page.

**Alternative rejected:** a rung-4 head with a `final` marker (Q1 (b)).

### A.3 Storage: holdings keyed by `(K, R)`

- **Object kind.** A frozen holding is its own aggregate, not a share row and not an entitlement: a receipt is never stored as an entitlement with `expiry = null` (FZ `:148`). It holds the envelope, the receipt if any, the acceptance record, the manifest key if released (in the key store, never in an event payload), and the mirror root for a Read holder.
- **Events.** Publication, acceptance, release, detach and abandonment are events through `emit_strict`; the projection rebuilds every holding at startup, before the router accepts connections, so the frozen serving rule (A.7) and `HeldPublications` see them from the first request. Event names are proposed on the implementation PR.
- **Rebuilt at startup, from local bytes only.** For each holding, startup reads the index and the pages from the store and registers `R`, the page hashes and the content hashes before the router accepts connections. No sync will do it later. A missing or unreadable blob does not stop the node: the bytes can still come from another holder, unlike an owned Space's history (SPACE-016). What the node cannot list it does not serve, and the holding is reported incomplete, by name, until a re-fetch completes it.
- **The frozen index is separate.** `BlobShareIndex` is keyed by a 32-byte Space id (`packages/backend/src/protocol/blob_auth.rs:124`), so two publications under one `K` would share a row. Frozen hashes live in an index owned by the frozen service and keyed by `(K, R)`.
- **Reclamation.** Every hash of a holding joins the live set of a sweep beside the document, tag and owned v2 references (`packages/backend/src/services/blob_reclaim.rs:197`). Without it, removing another Space that references the same bytes would delete them from a frozen holding.
- **Two bundles under one `K`.** The holding key is `(K, R)`. A second envelope with the same `K` and a different `R` is a different publication: it gets its own holding if accepted, the node records an equivocation event naming both roots, and the API surfaces it; nothing is merged (FZ `:113`; Q2 caveat). An envelope with the same `(K, R)` and a different `issued_at` is the same publication; the first accepted envelope is kept.
- **API identity.** Every frozen endpoint addresses a publication by `(K, R)`; `sharesList` lists a frozen holding with its kind and both values, so two publications under one `K` never collapse into one row.
- **`HeldPublications`.** The coverage call site reads its map from this projection instead of `none()`. It is keyed by `K` today (`packages/backend/src/protocol/coverage.rs:20`); it becomes keyed by `(K, R)` so it can hold both publications of an equivocating `K`. No request consumes it yet (§ O).

**Alternative rejected:** storing a frozen publication as a share row with a kind column. Every share path — removal, purge, grants, the share index — would have to branch on kind, and the owned lifecycle it carries is the one the decision removed.

### A.4 Holder accept and informed consent

- **Verification first.** Accept runs the A.2 pass; a bundle that fails is refused with the failing step named, and nothing is stored.
- **Consent copy.** Before the record is written the client states plainly, in both locales: this grant never expires; the publisher cannot revoke it; nobody can purge the content; what you hold and serve is bounded only by your own quota (FZ `:138`).
- **The record.** `{receipt_id, accepted_at, quota_bytes, serving}`, local and signed by nobody else. A bearer holder with no receipt writes the same record bound to `(K, R)` directly (FZ `:138`). `serving` has no default: the accept call requires the holder to state it.
- **Quota.** Full holding is the only shape this story ships (partial holding is § O), so accept refuses a quota below the publication's ciphertext size and says why. The check lives in accept, not in the record format, so a later partial-holding door changes the check and nothing stored (FZ `:230`).
- **Abandon.** The user abandons through the same removal action as any other Space: the record is dropped, the bytes follow today's reclaim rules and nothing is announced (FZ `:138`; SPACE-007). SPACE-004's persistent marker lives in a share's `sync:` stream, which a frozen holding does not have, so the abandon event in the holding's own stream is what keeps it gone after a restart. Accepting the same `(K, R)` again later is allowed and writes a new record: SPACE-008 protects a namespace that could resume with stale state, and a frozen publication has no state to resume.
- **What a Read holder materialises.** The decrypted snapshot goes to the holder's mirror root through the shared reconciler, as an owned v2 holder's does (`v2_manifest_input`, `packages/backend/src/services/space_v2/holder.rs:631`; SYNC-026), so selection, name policy and the conflict rule apply unchanged. It runs once and again only when the user changes the selection or restores a path; there is no head to poll. A Fetch-only holder materialises nothing and keeps ciphertext only.

### A.5 Key release and delivery

- **The bundle.** A reader's release is `{receipt, manifest key}`; the manifest's entries carry every content key (FZ `:154`). The Space secret is never in it (Q3).
- **Holder-bound session.** The manifest key travels only over an authenticated QUIC session to the holder's NodeId, the K1 analogue (FZ `:152`); a Fetch-only holder's delivery carries no key material.
- **Delivery channel** — Open question 1. Provisional branch: a frozen claim on the existing entitlement-claim transport (`packages/backend/src/protocol/entitlement_claim.rs`), where a release token handed to each declared holder admits one claim that returns `{envelope, receipt, manifest key if Read, the publisher's address}`; the claim creates no entitlement projection and no grant, and the token follows the existing invite lifetime and `max_uses` rules (`specs/authorization.md:132`) with no new constant.
- **Minted receipts outlive `K`.** Receipts are signed at publication, so deliveries still pending at detach complete after `K` is gone; only minting new receipts needs `K`.
- **Bearer hand-over.** Any holder may hand `{envelope, manifest key if it holds one, its own address}` onward through the same channel, minus a receipt. The recipient holds, reads and serves like any other holder and stays outside the coverage exchange (FZ `:152`; Q2 consequence).

**Alternative rejected:** releasing the manifest key on the byte plane or in the envelope. The byte plane carries no capability (WIRE `:16`), and an envelope carrying a key would make every seed a reader.

### A.6 Detach

- **Trigger** — Open question 2. Provisional branch: an explicit owner action, proposed as `POST /api/frozenDetach`; until it runs, the publisher may mint receipts for further holders while `K` survives (FZ `:144`), and the UI shows the publication as not detached.
- **What detach does, in order.** The key store is a file and the event log is SQLite, so one batch cannot cover both:
  1. one `emit_strict` batch records the detach event, which also drops the owner-side publication state (pending mint inputs, the publish form's holder list). From here the node refuses to mint for this publication, whether or not the key is still on disk;
  2. the key record is replaced by one without `K`: written to a temporary file, synced, renamed over the old one;
  3. the call reports success only after step 2.
- **Recovery.** Startup removes `K` from every publication whose stream says detached before the router accepts connections. A crash between the steps therefore ends detached, and a failed step 2 returns an error, leaves the publication shown as "detached, key not yet destroyed", and is retried by the same call. The opposite order could destroy `K` with no record of why.
- **What destruction means.** The file no longer holds `K`. As with `KeyStore::purge`, a copy-on-write filesystem, an SSD or a backup may keep old bytes; the UI does not promise otherwise.
- **The key record.** `StoredSpaceKeys` holds `K`, the Space secret and the epoch keys together, `K` is mandatory in it, the file's existence is what `has_space_key` reads as ownership, and `purge` removes all of it (`packages/backend/src/services/space_v2/key_store.rs:22`, `packages/backend/src/services/space_v2/key_store.rs:167`, `packages/backend/src/services/space_v2/key_store.rs:232`). A frozen publication therefore gets its own record type, keyed by `(K, R)`, in its own directory: `K` optional, the Space secret optional, the manifest key. `has_space_key` and `any_space` never see it, so a publisher is never taken for the owner of an owned v2 Space. A Read holder's record carries the manifest key only.
- **What detach leaves.** It leaves the publisher's holding — envelope, receipts already minted, the manifest key, the bytes and serving on — untouched, because the publisher is now an ordinary serving holder (Q5), silently.
- **No watcher, no read-sync.** A frozen publication never registers either (A.1), and detach asserts it: after detach and a restart the node holds no watcher and no read-sync task for `(K, R)` and no `K` in the key store.
- **Local only.** Nothing is announced; there is no authority channel left (FZ `:244`).
- **The Space secret** — Open question 3. Provisional branch: kept in the frozen key record, which can now outlive `K`.
- **Way out.** A publisher that wants its copy gone removes the publication like any other Space (Q5; SPACE-004).

### A.7 Read-only serving on the byte plane

**The rule.** A fetch of a hash referenced by at least one frozen holding on this node, and by no v1 Space on this node, is served when this node holds the bytes, and its serving switch is on for a holding referencing the hash. No receipt is presented and no grant is consulted (FZ `:183-185`; WIRE `:16`). A refusal writes no entry anywhere and revokes nothing.

**Local policy in this story is the serving switch.** FZ `:183` also names per-NodeId rate limits and a local refusal list. Neither exists for any Space kind, and both belong to every byte-plane population rather than to the frozen one: rate limiting is #29, which the owner deferred, and a refusal list has no card (§ O). The decision is one function with the requester's NodeId in hand, so either can be added there without a format change.

**Strict mode is not bypassed.** `AuthHook` runs at the handshake and knows the peer and the ALPN, never the hash, so an exception "for frozen holdings" cannot be expressed there: letting a stranger in for a frozen hash lets it in for the whole blob ALPN. A node in Strict mode therefore serves frozen holdings only to peers its transport gate already admits, and serving to strangers needs Open mode, the default. That is the owner's own choice of a closed network, and local policy may always refuse (FZ `:185`). In Strict mode the accept view and the sync status say that this node does not serve the publication to unknown peers.

**Why it goes authoritative ahead of the owned cutover.** The issue leaves this to the Canvas. The rung-3a reason for keeping the owned rule in shadow — "Before signed heads, "the newest head" is not anyone's attested state" (A3A `:244`) — has no subject here: the frozen rule consults no head and no deny list. The bytes are ciphertext under per-publication keys, the property rung 4 used to make R6 authoritative for v2 hashes (R4C Owner answers 7 `:502`). And serving stays independent of control-plane liveness, which A3A `:244` requires.

- Hashes any v1 Space on this node references keep the projected-grant gate, and the 3b shadow keeps running for them. Hashes referenced only by owned v2 Spaces follow rung 4's rule. A hash referenced by both an owned v2 Space and a frozen holding is served when either rule allows it. The frozen rule never widens a v1 decision.
- The frozen lookup runs for every request, before the decision, like the share-index read and the grant projection beside it, so a refusal still does not tell a peer which hashes this node tracks (AUTH-021).
- The frozen index (A.3) learns its hashes from `R`, the index and the storage sections of the pages the node holds, at accept and again at every startup.
- **Serving switch.** The acceptance record's `serving` is the switch (A.4), changeable at any time; the publisher's is on (Q5).
- **Store copies** — Open question 5 decides what a Read holder that serves keeps on disk. Provisional branch: rung 4's serving-on behaviour (the store copy stays beside the materialised plaintext).

**Alternative rejected:** keep frozen hashes behind the projected-grant gate until the owned cutover. No grant exists for a frozen holder, so only nodes nobody fetches from could serve, and the story's verification (a third peer fetches after the publisher detaches) could not pass.

### A.8 Mutation refused before disk

A frozen Space never changes (`idea/write.md:7`). Every path that could change one is refused before any byte reaches disk:

- **Watcher.** Never started for a frozen publication; a direct call for one is refused by both the v1 `start_watcher` (`packages/backend/src/fs/watcher.rs:595`) and the owned v2 `start_owner_watcher` (`packages/backend/src/services/space_v2/watcher.rs:45`).
- **Invites.** An invite with Write for a frozen publication is refused with an explicit error, beside the owned v2 refusal (`packages/backend/src/services/share_service/invites.rs:114`).
- **Re-share write forward.** A write op naming a frozen publication is refused before `process` stages anything (`packages/backend/src/protocol/reshare_write.rs:171`).
- **Conflict resolution and any API that writes into a Space.** Refused for a frozen publication; the endpoints that only change local materialisation (`shareFreePath`, `shareRestorePath`) stay allowed, because they change the holder's disk, not the publication.
- **Space ALPN.** No request variant is appended by this story, so nothing can submit a change there; a frozen proof stays refused at dispatch (`packages/backend/src/protocol/space.rs:153`).
- **Local edits in a Read holder's mirror** never travel: no watcher exists to publish them, and the mirror conflict rule of `specs/space-identity.md` § "Local Mirror File Conflict Rule" applies to re-materialisation.

### A.9 Coverage — the easier start and the sole-holder alert

- **Piece.** One blob: a page or a content blob. Range granularity belongs to the partial-holding and proof-of-possession doors (FZ `:229-232`).
- **The count.** For each piece of a publication it holds, a node counts distinct reachable serving holders: itself when it holds the piece with serving on, plus each peer that served this node that piece and is currently reachable by the fetch path's own state (FZ `:221`). Reachability reuses the provider state the fetch path already keeps — a parked provider (SYNC-009) counts as unreachable — and introduces no new window in the provisional branch (Open question 4).
- **What the node must remember.** Provider state is in memory only, and a holder that has every piece never fetches again. Counting from that state alone, every complete holder would report one after each restart and alert for good. The holding therefore stores, per publication, which peers served it which pieces. A stored peer that this process has not reached yet is **unconfirmed**: the report shows it separately, never inside the count.
- **The alert.** Fires when any piece's count is one and no unconfirmed peer is left for that piece, as the issue's acceptance criterion fixes; while unconfirmed peers remain, the report says "not confirmed since start" instead of raising an alert. Whether and how often a complete holder probes a stored peer to confirm it is Open question 4.
- **The publisher's view.** A publisher fetches nothing from anyone, so under the easier start its count is one until it learns of a serving peer. The text says "no other serving holder is known to this node", not that none exists.
- **The full-copy condition.** The full-copy threshold below which the second condition fires is measured by the controlled-abandonment test and ships disabled until then (FZ `:199`; Open question 4).
- **The blind spot, named.** A node sees only its own view; a serving holder it never fetched from is not counted. The report says so beside the number, and nothing in the product says "safely backed up" (FZ `:203`, `:221`).
- **Surface.** The counts and the alert appear in the frozen holding's sync status (`GET /api/shareSyncProgress`, `specs/sync-reconciliation.md` § "Sync Progress Reporting") and in the web client's Space view.
- **Growth.** State is `piece count × known serving peers` per publication, and it is stored. The piece count is fixed at publication; the peers are only those this node chose to fetch from, so an outsider cannot add a row, and abandoning the holding deletes them.

### A.10 Spec promotion — sections, not IDs

No ID is minted by this Canvas. Each statement is minted from the owning section's next free ID when its implementation lands, bound to the named test, and `node scripts/check-invariants.mjs --write` runs in the same commit.

| Owning section (new or existing)                         | Statement                                                                                                                                                                                                                                                | Bound test (implementation target)                                                                    |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `specs/space-identity.md` — new § "Frozen Space"         | A frozen Space is born by its own publish path; it has a random `K`, no `iroh-docs` document, an envelope signed by `K` with no listing field, and one receipt per declared holder, the declared set possibly empty.                                     | `publish_with_an_empty_holder_set`, `publish_mints_one_receipt_per_declared_holder`                   |
| `specs/space-identity.md` § "Frozen Space"               | A frozen holding is keyed by `(K, R)`; a second envelope under the same `K` with another root is a different publication, recorded as equivocation and never merged.                                                                                     | `second_bundle_under_the_same_k_is_a_different_publication`                                           |
| `specs/space-identity.md` § "Frozen Space"               | After detach the publisher holds no `K`, runs no watcher or read-sync for the publication, and serves it as an ordinary holder; the state survives a restart, and a crash during detach ends detached.                                                   | `detached_publisher_holds_no_k_and_still_serves_after_restart`                                        |
| `specs/sync-reconciliation.md` — new § "Frozen Holdings" | Accept verifies the bundle offline once and writes a local acceptance record after the consent copy; a bearer holder without a receipt reads and serves.                                                                                                 | `accept_refuses_a_bundle_that_fails_verification`, `bearer_holder_without_a_receipt_reads_and_serves` |
| `specs/sync-reconciliation.md` § "Frozen Holdings"       | Every write path is refused for a frozen publication before any byte reaches disk.                                                                                                                                                                       | `every_mutation_path_is_refused_before_disk`                                                          |
| `specs/sync-reconciliation.md` § "Frozen Holdings"       | A holder reports a per-piece count of reachable serving holders over itself and the peers it fetched from, and raises the sole-holder alert at a count of one; a peer not reached since start is reported as unconfirmed, not counted.                   | `sole_holder_alert_fires_at_a_count_of_one`, `controlled_abandonment_steps_the_count_down`            |
| `specs/authorization.md` — new § "Frozen Serving"        | A hash referenced only by frozen holdings on this node is served when held and serving is on; no receipt is presented and no grant is consulted. Strict mode still decides at the handshake. Hashes a v1 Space references keep the projected-grant gate. | `frozen_hash_is_served_without_a_grant`, `frozen_rule_never_widens_a_v1_hash`                         |
| `specs/authorization.md` § "Frozen Serving"              | A Fetch-only holder receives no key material; a Read holder receives the manifest key and never the Space secret.                                                                                                                                        | `fetch_only_frozen_holder_receives_no_key_material`, `frozen_release_never_carries_the_space_secret`  |

- `packages/protocol/WIRE.md` gains § Frozen envelope, the bundle verification order and the delivery shape in the protocol PR (Task 0), not in this Canvas.
- AUTH-048 is unchanged: no request presents a receipt in this story.

---

## S — Steps / Tasks

Ordered by dependency. Rung 4 is merged, so every task can start once its open questions are answered. Where an open question is unanswered, the task implements the named provisional branch.

### Task 0 — Protocol PR: the envelope and the bundle verifier

- **Files:** `packages/protocol/src/frozen.rs` (or a `frozen` submodule), `packages/protocol/WIRE.md`, `packages/protocol/tests/`.
- **Shape:** A.2 — `FrozenEnvelope` with its own domain tag, `sign_envelope`, `verify_envelope`, and the bundle verification of A.2 over `SnapshotIndex` and `Page`, with `R` = `snapshot_root`; the delivery payload shape from Open question 1's branch. WIRE gains § Frozen envelope.
- **Tests:** `envelope_signature_verifies_under_k`, `envelope_signed_by_another_key_is_refused`, `envelope_tag_differs_from_receipt_tag`, `r_is_the_hash_of_the_snapshot_index`, `page_outside_the_index_is_refused`, `owned_snapshot_is_refused_as_frozen`, `storage_section_must_match_the_entries`, `envelope_has_no_listing_field`, `every_envelope_field_is_bounded_before_allocation`.
- **Completion:** `cargo test -p kinhive-protocol` is green.

### Task 1 — Publish

- **Files:** a frozen service module under `packages/backend/src/services/`, its reducer under `packages/backend/src/domain/`, `packages/backend/src/routes.rs` and the handlers (`frozenPublish`), `packages/backend/src/services/space_v2/key_store.rs` (the frozen key record of A.6 beside the owned one), the OpenAPI artefacts (handler attribute, `paths(...)`, `components(schemas(...))`, then the regenerated OpenAPI JSON, type and zod artefacts).
- **Shape:** A.1 and A.3: one scan, pages and blobs under the manifest key, envelope, receipts, the publisher's own holding, events.
- **Tests:** `publish_with_an_empty_holder_set`, `publish_mints_one_receipt_per_declared_holder`, `publish_starts_no_watcher`, `publish_creates_no_docs_namespace`, `receipt_rights_follow_the_release`, `file_changed_during_the_scan_fails_the_publication`, `interrupted_publication_leaves_no_key`, `publisher_is_not_an_owned_v2_owner`.
- **Completion:** a publication exists end to end and survives a restart.

### Task 2 — Storage, equivocation and accept

- **Files:** the frozen reducer and projection, `packages/backend/src/protocol/coverage.rs` (`HeldPublications` from the projection, keyed by `(K, R)`), the accept handler (`frozenAccept`), the `sharesList` projection, `packages/backend/src/startup.rs` (restore holdings and their index before the router accepts), `packages/backend/src/services/blob_reclaim.rs` (the live set).
- **Shape:** A.3 and A.4.
- **Tests:** `second_bundle_under_the_same_k_is_a_different_publication`, `same_k_and_root_with_another_issued_at_is_the_same_publication`, `accept_refuses_a_bundle_that_fails_verification`, `accept_requires_an_explicit_serving_choice`, `accept_refuses_a_quota_below_the_publication_size`, `held_publications_admits_a_receipt_for_a_held_publication`, `holdings_are_restored_after_restart`, `incomplete_holding_does_not_stop_the_node`, `reclaim_keeps_a_hash_a_frozen_holding_references`, `abandoned_holding_stays_gone_and_can_be_accepted_again`.
- **Completion:** two nodes hold the same publication with independent acceptance records.

### Task 3 — Release and bearer hand-over

- **Files:** `packages/backend/src/protocol/entitlement_claim.rs` (the provisional branch of Open question 1), the frozen service.
- **Shape:** A.5.
- **Tests:** `declared_reader_receives_the_manifest_key_over_its_session`, `fetch_only_frozen_holder_receives_no_key_material`, `frozen_release_never_carries_the_space_secret`, `frozen_claim_creates_no_entitlement_or_grant`, `pending_release_completes_after_detach`, `bearer_holder_without_a_receipt_reads_and_serves`.
- **Completion:** a declared reader, a declared Fetch-only holder and a bearer reader each reach their holding.

### Task 4 — Detach

- **Files:** the frozen service, the handler (`frozenDetach`), `packages/backend/src/services/space_v2/key_store.rs` (drop `K`, keep the rest), `packages/backend/src/startup.rs` (finish an interrupted detach), `packages/backend/src/fs/watcher.rs` and `packages/backend/src/services/share_service/sync_registration.rs` (refusals for a frozen id).
- **Shape:** A.6.
- **Tests:** `detached_publisher_holds_no_k_and_still_serves_after_restart`, `detach_announces_nothing`, `no_receipt_can_be_minted_after_detach`, `detach_interrupted_before_key_deletion_completes_at_startup`, `failed_key_deletion_is_reported_and_retried`, `detach_keeps_the_manifest_key_and_the_space_secret`, `removal_after_detach_follows_space_004`.
- **Completion:** acceptance criterion 3 of #41 holds in a restart test.

### Task 5 — The frozen serving rule

- **Files:** `packages/backend/src/protocol/blob_auth.rs`, the frozen index of A.3, the serving switch.
- **Shape:** A.7.
- **Tests:** `frozen_hash_is_served_without_a_grant`, `frozen_hash_is_refused_when_serving_is_off`, `frozen_rule_never_widens_a_v1_hash`, `strict_mode_refuses_a_stranger_before_the_frozen_rule`, `serving_survives_a_holder_restart_without_a_sync`, `third_peer_fetches_after_the_publisher_detaches` (three-peer harness).
- **Completion:** the story's manual verification path (publish, detach, restart, fetch from a third peer) passes as an integration test.

### Task 6 — Mutation refusal

- **Files:** `packages/backend/src/services/share_service/invites.rs`, `packages/backend/src/protocol/reshare_write.rs`, `packages/backend/src/fs/watcher.rs`, `packages/backend/src/services/space_v2/watcher.rs`, the conflict-resolution handlers.
- **Shape:** A.8.
- **Tests:** `every_mutation_path_is_refused_before_disk` (a `TempDir` integration test that drives each path and asserts the publication's pages, blobs and mirror are byte-identical afterwards), `write_invite_for_a_frozen_publication_is_refused`, `reshare_write_for_a_frozen_publication_is_refused`.
- **Completion:** acceptance criterion 5 of #41 holds.

### Task 7 — Coverage and the sole-holder alert

- **Files:** a coverage module beside the frozen service, the sync-progress projection, `packages/web/src/client` (the Space view), `packages/web/src/client/i18n/en.mts`, `packages/web/src/client/i18n/pl.mts`.
- **Shape:** A.9, plus the accept consent copy and the publish and detach actions in the web client.
- **Tests:** `sole_holder_alert_fires_at_a_count_of_one`, `controlled_abandonment_steps_the_count_down` (holders abandon one by one; the count and the alert are asserted at each step and the measured series is printed for Open question 4), `parked_provider_is_not_counted`, `restart_reports_unconfirmed_peers_and_raises_no_alert`, `report_names_the_blind_spot`; web unit tests for the consent copy in both locales.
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
- **Per-NodeId rate limits on serving (#29).** Deferred by the owner for every surface; this story adds no limiter.
- **A local refusal list.** FZ `:185` allows it for any provider. It has no card and no surface today, and it would apply to every Space kind; until it exists, turning serving off is the only refusal.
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
- No publisher or holder of a frozen publication is reported as the owner of an owned v2 Space.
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
   - (a) Ship the count-of-one alert only; run the controlled-abandonment test, record the series on #41, and set the threshold and any window from it; reachability reuses today's provider state (SYNC-009) with no new window. That state is in memory and a complete holder never fetches again, so after a restart its stored peers stay unconfirmed (A.9) unless the node probes them; the probe's shape and interval come from the same measurement.
   - (b) Ship provisional constants now and re-measure later. Cost: a number no measurement supports reaches users as a warning level.
   - Recommendation: (a).
   - Provisional branch: (a); the second condition ships disabled.
5. **What a serving Read holder keeps on disk (blocks Task 5's store behaviour for readers).** The owner treats a served file that costs about twice its size as a blocker. Under rung 4's serving-on behaviour (R4C A.7 `:231`) a serving reader keeps the ciphertext store copy beside its plaintext — and the publisher serves by default (Q5), so every publication starts at two copies on the publisher's disk.
   - (a) Inherit rung 4's behaviour. Cost: two copies on every serving reader, the publisher included.
   - (b) Serve ciphertext regenerated on demand from the plaintext: keyed-convergent encryption is deterministic, so a serving reader keeps the plaintext plus the BLAKE3 verification data and re-encrypts a requested range. Cost: a custom serving path beside iroh-blobs' store, unmeasured; a plaintext change on disk must stop serving the old hash.
   - (c) The publisher keeps ciphertext only and serves as a Fetch-shape holder, leaving the source files as the user's own. Cost: still two copies on the publisher's disk, because the source files stay.
   - Recommendation: (b), spiked before Task 5 and decided for both Space kinds together, since rung 4's owned v2 serving has the same shape. A Fetch-only holder already keeps one copy (ciphertext only) under every option.
   - Provisional branch: (a) in tests only; the implementation PR does not leave draft until this is answered.
