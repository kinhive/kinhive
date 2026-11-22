# Analysis: The frozen ownerless Space — freeze semantics, availability and invariants

| Field      | Value                                                                                                                           |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------- |
| ID         | GH-539-202611210430                                                                                                             |
| Date       | 2026-11-21                                                                                                                      |
| Type       | Analysis — design record only (docs, no code, no `specs/` rules, nothing compiles)                                              |
| Title      | Frozen ownerless Space — freeze semantics, availability and invariants                                                          |
| Status     | Active — a draft for owner review, not a settled spec                                                                           |
| Stacked on | R8 (`GGQPA-XXX-202610300057`, PR #523), the immortality analysis § 8.3 owner decision (#525), the idea layer (#527, #556, #562) |

## Status

- State: Active
- Readiness: not Canvas-ready — § 10 holds the forks the owner must pick first (artefact shape, `K` private-key destruction, secret release, coverage admission, publisher after detach, holder identity in receipts); the mechanics inside §§ 3–9 are settled enough to frame each question.
- Source: #539

## 1. Business input

### 1.1 The owner decision this card inherits (verbatim, review #525, § 8.3)

> **Direction: the frozen Space** ("Idźmy w zamrożony Space"). A Space is published once, its keys are given to a fixed set of holders, and the owner may then disappear; after the freeze no authoritative function is needed and every holder is an equal seed of the ciphertext. The costs are the ones the catalogue already names: no revocation after the freeze, no membership control once a key is out, purge impossible by construction. The mechanics and invariants go to **#539**, which depends on this PR — the base principles and base invariants come first, the frozen-Space details later.

> **Q3 — frozen grants never expire.** A frozen Space is published as a new Space: the content is republished under a new secret and each holder in the fixed set receives a termless receipt, verifiable offline against `K`; after the freeze there are no liveness receipts and no lease left to refresh, so the acceptance lease (P-CAP-15) stops applying to that Space. The scope is frozen Spaces only: an owned Space without a successor still dies on its leases — its availability is the owner's policy, a frozen Space's availability is a structural constant. The honest boundary of "forever": the protocol guarantees no expiry and no off switch — exactly what a torrent gives — not physical persistence; a holder may abandon the Space at will and the receipt binds honest clients, not a stranger's disk. Coverage per piece plus the sole-holder alert therefore stay in #539: they turn "lives forever" into something measurable rather than a promise.

> **Two modes, not three.** The `ephemeral` flag from § 8.1 Q1 collapses into "do not freeze": a Space is either owned (lease-governed, may die) or frozen (termless, torrent-shaped), and the flag no longer needs to exist.

> **What #539 inherits.** The renewal machinery disappears — renew-by-any-holder, horizons, post-freeze grace. What remains is the termless receipt format, the holder's informed consent at accept time (it knows the grant will not expire and sets its own quota), and the coverage signal. The cost named for the frozen Space stands: no revocation after the freeze, no membership control once a key is out, no purge by construction.

> **Partial holding stays an open door.** A collection no single node holds in full — a frozen Space initialised by a peer that holds everything, then served by peers selectively syncing chunks — is not built now, but nothing here may foreclose it.

> **Proof of possession stays on the shelf**, as a further extension: a peer may eventually have to prove it holds the fragments it declares. Keep it implementable; do not design it here.

_In the first quote, `this PR` is #525; the mechanics the decision routes are this record._

The issue adds the freeze semantics: a Space is **born** owned or frozen; there is no transition in either direction, and a re-publication is a new Space under a new secret; a frozen Space has no head chain — its published root is the whole history and verifies once, offline.

### 1.2 The base statements the record must not contradict

From `idea/` (merged on `main`: #527, #556, #562):

- `idea/protocol.md` — "**A Space is born owned or frozen, and keeps the shape it was born with.** An owned Space is governed: its owner orders change, its grants refresh, and revocation ends future access. A frozen Space is published once — its keys handed to a fixed set of holders — after which nothing needs an owner: every holder is an equal seed of ciphertext, the content never changes, and its grants never expire. The price is named, not hidden: after the freeze there is no revocation, no membership control and no purge. Changing a Space's shape means publishing its content as a new Space."
- `idea/app.md` — "A frozen Space keeps no owner role after publication: its holders are equal seeds, and readers and providers work there exactly as they do in an owned Space."
- `idea/read.md` — "**An owned Space has an official history.** A holder can verify that what it sees is current and can spot an owner-side equivocation without calling the owner. A frozen Space has no history to keep current — its published snapshot is the whole of it."
- `idea/protocol.md` — "**Holding implies the right to re-offer.** Anyone who holds content may serve it; whether they actually do is their own switch, not a second permission."
- `idea/app.md` — "**kinhive is a polite peer.** Our node honours deny entries it has seen, respects other peers' rate limits and quotas, and backs off when the other side refuses. **[client]** — on the wire there is no duty to obey a limit: enforcement is always the serving side's self-defence, never the requester's obligation."
- `idea/backup.md` — "**Continuity with no owner is what the frozen shape buys.** A frozen Space is published once to a fixed set of holders; its grants never expire, every holder is an equal seed, and nothing needs an owner after the freeze. The price is named, not hidden: no revocation, no membership control, no purge." and "**[client]** Our software shows backup it cannot verify — a coverage claim, a mirror count, a "safely backed up" that nothing measured. Where coverage is unknowable the software says so or stays silent."
- `idea/backup.md` — "**Who holds the Space's own secret.** A reader receives what decrypts; a pull holder never does. Whether anything else ever holds the Space's own secret stays open. The standing constraint: whoever holds it is a reader — it must never reach a peer that was only asked to keep bytes."
- `idea/write.md` — "A frozen Space never changes; publishing new content means a new Space."

### 1.3 Scope map and prohibitions

One named section per scope bullet: § 3 the artefact, § 4 the receipt, § 5 key release, § 6 the confidentiality boundary, § 7 coverage and the sole-holder alert, § 8 the open doors, § 9 the publisher-side detach, § 10 the open questions.

This card must not: edit `specs/`, coin normative IDs outside this analysis, produce implementation or a transition design (an owned Space never becomes frozen and vice versa — by decision, not by deferred engineering), or design the owned-Space lifecycle. The decision's Q2 — succession only is out of scope for the same reason: a frozen Space has no authority to succeed, and re-publication is the settled path. Where it names rule identifiers (`P-CAP-*`, `R*`, `AUTH-*`, `SPACE-*`) they are citations of existing records, and its own proposal rows are prefixed `FRZ-*` and are not normative until promoted.

**Not verified for this card.** Today's code paths were not re-checked — the specs mappings are stated at the spec level, and R8 is a design document, not implemented behaviour; § 8.2 of the immortality analysis lists what its own decision record left unverified (seed-pool formation, quorum freshness under a frozen head, lease-expiry drop rates — none of which this card re-measures).

## 2. Linked work

| Item                                                     | Relevance                                                                                                                                                                                                                                                    |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Immortality analysis (`GGQPA-XXX-202611180050`, PR #525) | The decision record this card inherits: § 8.1 open questions, § 8.2 unverified items, § 8.3 the owner pick quoted above                                                                                                                                      |
| R8 (`GGQPA-XXX-202610300057`, PR #523)                   | The substrate: `K` identity (§ 14.1), manifest pages and blobs (§ 6.5.3), key hierarchy (§ 6.5.4), acceptance leases (§ 6.5.14), hash-is-capability fetch (§ 14.7), growth laws (§ 7.9), the four replica questions and the coverage-signal opening (§ 14.8) |
| Invariant layers (`GGQPA-XXX-20261118`, PR #527)         | O17 (the frozen-Space decision), O9b (silence ends the grant, scoped to owned Spaces), roadmap step (c) which this card feeds                                                                                                                                |
| `idea/protocol.md`, `idea/app.md`, `idea/read.md` (#527) | The base statements quoted in § 1.2                                                                                                                                                                                                                          |
| `idea/write.md` (#556)                                   | The write area's scope: a frozen Space never changes; quoted in § 1.2                                                                                                                                                                                        |     |
| `idea/backup.md` (#562)                                  | Frozen continuity, the coverage-display gate and the secret-holder door the record maps onto (§ 4, § 7, § 10 Q3)                                                                                                                                             |
| Story 99 — issue #213                                    | Provider persistence after the origin departs; the frozen Space is its strongest form — the lease no longer bounds it                                                                                                                                        |
| Story 86 — issue #200, Story 91 — issue #205             | Purge consent and peer-side policy for destructive operations — the costs the freeze forgoes                                                                                                                                                                 |
| `specs/authorization.md`, `specs/space-identity.md`      | Today's enforced gates the design maps onto (§ 4, § 6, § 9)                                                                                                                                                                                                  |

## 3. The frozen artefact

**What the genesis root commits to.** A frozen Space is a different object kind, born at publication — not a state an owned Space reaches. Its artefact is one signed, self-verifying bundle:

- **The envelope** — `{space: K, kind: frozen, root: R, issued_at, issuer chain, signature}`. The issuer chain is the publishing device's certificate up to `K` (R8 § 14.1); a `root_i`→`K` certificate is carried as an optional provenance field — `root_i` is already public as a verification target and the chain links `K` to `root_i`, a per-Space seed-derived root that is itself only a pseudonym — it names no owner (O15). `kind` is intrinsic: the object type itself says "no successor can ever be valid", so nothing stores a lifecycle state — the Space's shape is a fact of the signed object, not a record anyone keeps.
- **The manifest root `R`** — the Merkle root over the page set, exactly the owned-Space manifest structure (R8 § 6.5.3): each entry holds the path (encrypted), the file metadata, the content hash list and the per-version content key.
- **The pages** — encrypted with the single epoch key using deterministic SIV-style encryption; each page is itself a content-addressed blob a provider can store and serve without keys.
- **The blobs** — chunked-AEAD ciphertext, BLAKE3-content-addressed; a fetcher verifies every range against the hash as it arrives.

Paths live inside the encrypted pages: the storage layer sees ciphertext hashes, sizes and the envelope; the meaning layer (paths, metadata, content keys) opens only with the epoch key — the same two-layer split as the owned design (R8 § 6.5.3), which is what lets pull-only holders seed what they cannot read.

**What a holder verifies, once, offline, before it seeds.**

1. The envelope: the issuer's device certificate chains to `K`, and the signature verifies over the whole envelope. `K` is the trust anchor the publication channel already delivered.
2. The root: every page's hash is covered by `R`.
3. Every blob: its hash names its ciphertext — content addressing makes this free on every verified range read.
4. Readers additionally decrypt each page under the epoch key and check it against `R`; a pull holder stops at step 3.

After that one pass the holder needs no clock, no freshness check and no quorum — there is nothing newer to wait for. The quorum head read (R8 § 14.5, the mechanism behind invariant R9) has no subject here: with one immutable root there is nothing to be stale about, and no equivocation that a second head could carry.

```mermaid
flowchart LR
  ENV["frozen envelope<br/>{K, kind, root R, issued_at}<br/>sig by K-certified device"] --> R["manifest root R<br/>Merkle"]
  R --> P["encrypted pages<br/>path_enc, metadata,<br/>hash list, content key"]
  P --> B["ciphertext blobs<br/>BLAKE3-addressed"]
  K["K - the Space's identity<br/>trust anchor"] -->|certifies| ENV
  H["holder verifies once, offline"] -.->|1 chain + signature| ENV
  H -.->|2 Merkle membership| P
  H -.->|3 hash = ciphertext| B
  H -.->|4 epoch key, readers only| P
```

**The equivocation residual.** If two frozen bundles ever exist under one `K` — the publisher signed twice, or `K` leaked before destruction — they are two publications, not two versions. The receipt binds `root` (§ 4), so membership is in the `(K, root)` pair, not in `K` alone; a holder treats a second bundle under the same `K` as a different Space sharing an identity key — detectable, reportable, never merged.

**Easier start.** The artefact is the immortality analysis's Option B with its head slot closed: the cheap first phase is the export/verify tooling — a signed bundle plus a verifier — which proves the format and the verification path before the born-frozen creation path exists. The cheap phase costs only the tooling; migration to the target costs holders nothing (verified bytes do not change) and the publisher only the new creation path — an exported bundle is not a frozen Space and cannot become one, because freezing is a birth property, not a state.

## 4. The termless receipt

**Format (FRZ-1, proposal).**

| Field        | Contents                                                                                                  |
| ------------ | --------------------------------------------------------------------------------------------------------- |
| `version`    | format version                                                                                            |
| `space`      | `K`                                                                                                       |
| `root`       | `R` — the publication the grant belongs to                                                                |
| `holder`     | the holder's identity — NodeId for v1, per-Space key if Q6 lands (§ 10)                                   |
| `rights`     | Fetch always (Serve implied, the holder's own switch); Read when key material was released to this holder |
| `receipt_id` | unique id                                                                                                 |
| `issued_at`  | publication timestamp                                                                                     |
| `signature`  | by the `K`-certified publisher device                                                                     |

The termlessness is **structural**: the object carries no expiry, no window, no renewal policy and no line id — there is no field that can lapse. This is the deliberate inversion of P-CAP-24's "no capability is ever issued without an expiry", and its scope is stated: that inversion holds for frozen grants only; owned Spaces keep every window, line, dormancy and extension rule (P-CAP-24…P-CAP-29) unchanged. The same scoping applies to the rest of the renewal machinery — "The renewal machinery disappears — renew-by-any-holder, horizons, post-freeze grace" — for frozen Spaces only.

**What it binds.** `(K, R)` — the specific publication — and a holder identity (§ 10 Q6). Verification is offline against `K`: chain plus signature, and nothing else must ever be consulted — no expiry (there is none), no deny list (there is none, § 6), no window, no grant log, no freshness. That is the difference from an owned-Space capability, which also verifies offline but then must be checked against expiry and the deny list.

**The holder's informed consent at accept.** The holder signs a **local** acceptance record — the lease's descendant with the refresh removed: `{receipt_id, accepted_at, quota_bytes, serving: on|off}`. Informed means the client states plainly at accept time: this grant never expires; the publisher cannot revoke it; nobody can purge the content; what you hold and serve is bounded only by your own quota. The record is a fact, not a state machine: consent is the absence of a local abandon, which needs no object of its own — a holder that abandons the Space drops the record, and whether it also frees the bytes is its own storage decision (O9b's rule carries over: nothing about an ended holding deletes the copy by itself). The delivery direction is compatible with `idea/backup.md`'s "a backup is offered, not asked for": the fixed set is defined at creation and the acceptance record is the holder's consent, either way.

**Its own quota.** The quota declaration is the Store contract's descendant with no counterparty (P-CAP-10): a self-minted bound on bytes stored and served, accounted locally and verified by no one. A holder that misreports its quota fools only its own accounting — enforcement is the serving side's self-defence (O18), never a second permission.

**Where the receipt is checked.** Only on the holder-set control plane: admission to the coverage exchange (§ 7) and, if a later door wants it, proof of membership in the fixed set. It is never presented on the bytes plane — a fetch carries no receipt, because the hash is the capability (§ 6). Presentation is rare by construction, so the check never sits on a hot path.

**Growth.** The receipt set is fixed at publication — one per holder — and cannot grow: no minting function exists post-freeze, and a surviving `K`-certified signing key — the `K` private key or any certified publisher device key, the only materials whose signatures verify — is the only way to forge one (§ 10, Q2). The holder-side acceptance record is one local row, pruned when the holder abandons the Space. No actor can force growth: the set is closed, and outsiders hold no `K`-signed receipts to replay.

### Mapping onto today's gates

`specs/authorization.md` § "Entitlement Model" gives today's grant object: entitlements with `max_uses`, expiry and a sweep that cascades revocation (AUTH-004, AUTH-011). A frozen receipt is not an entitlement — there is no deadline for a sweep to enforce and no revocation to cascade — so it lands as a different object kind, not as an entitlement with `expiry = null`; storing the latter would import the lifecycle matrix the decision removed. The fixed-set delivery at publication is an issuance event like a grant, and it is the last grant-shaped event the Space ever has.

## 5. Key release

**To the fixed holder set, at publication.** The set is defined when the frozen Space is created. At publication each holder receives its receipt, and each holder whose rights include Read additionally receives the epoch key wrapped to a holder-bound session — the K1 analogue (R8 § 6.5.4), trivially online because the publisher is present by definition. K2's pre-sealed envelopes are unneeded: release happens once, to a set the publisher knows, while it is still present. There are no latecomers — the set is fixed; after publication key material moves only holder-to-holder as a bearer artefact, which is § 6's subject, not a protocol path.

**The final epoch.** Exactly one epoch exists — the publication epoch. Epoch rotation exists to protect content sequenced after a revocation (P-CAP-07), and nothing is ever sequenced and nothing is ever revoked, so rotation has no trigger: P-CAP-07 and P-CAP-23's retention rule keep their scope on owned Spaces. The release bundle a reader holds is therefore final in both senses: `{receipt, epoch key}` opens the manifest, and the manifest's entries carry every content key.

**Secret state.** Whether the Space secret joins the release bundle is § 10 Q3. The minimal bundle is the epoch key alone: the entries already carry the content keys, so the secret buys a reader nothing it needs — its only extra power is arithmetic re-derivation from a plaintext hash, which is the residue invariant R5 already concedes.

**Publisher-side key state after release** belongs to the detach (§ 9) and to Q2: whether the `K` private key, every `K`-certified publisher device key (which mints receipts and envelopes indistinguishably from `K` itself), and the publisher's own copies of the epoch key and secret are destroyed as part of it.

```mermaid
sequenceDiagram
  participant P as Publisher (K-certified device)
  participant H as Holders - fixed set, defined at creation
  participant B as Bytes plane - any holder, any provider
  P->>P: publish frozen envelope {K, root R}
  loop each holder in the fixed set
    P->>H: receipt {K, R, holder, rights} - termless
    opt rights include Read
      P->>H: epoch key wrapped to holder-bound session
    end
  end
  Note over P: detach - local only (§ 9)
  H->>H: verify once, offline - then equal seeds
  H->>B: serve ciphertext - hash is the capability
```

## 6. The confidentiality boundary

**Post-freeze keys are bearer artefacts.** `{ciphertext}` fetches and serves; `{ciphertext + epoch key}` reads everything. Holder binding does not survive on the wire because no verifier role remains that could check it — the fixed set is the _declared_ distribution at publication, not a boundary that holds afterwards. This is the price named, not hidden: no membership control once a key is out. A leaked key leaks the Space permanently and irreversibly, and a key passed on deliberately is indistinguishable from a leak — both are accepted consequences of termless bearer material, and the honest statement is that confidentiality equals the secrecy of the bundle times the discretion of every holder who ever held it.

**The receipt binds consent, not access.** An honest client consults the receipt to decide its own behaviour — hold, serve, decrypt, join the coverage exchange — and the acceptance record is what tells it the grant is real and standing. A hostile fork needs nothing: re-serving bytes is not something the protocol can prevent, which the idea layer already accepts ("an onward recipient gains bytes, not keys" — and a recipient who also obtained keys has the whole of it, which is the same boundary stated from the other side).

**No deny list.** The frozen artefact carries no `denied` register and nobody can ever publish one: there is no sequencer, and a `K`-signed deny list is exactly the post-freeze authority the decision removes. The owned-Space fetch rule — serve unless the requester's NodeId is on the newest held head's deny list (R8 § 14.7) — therefore has no register to consult here, and the frozen fetch rule reduces to: **serve if you hold the hash and your own policy allows** (quota, per-NodeId rate limits, a local refusal). Scope of the retirement: the deny list and its rules (P-CAP-13, P-CAP-22, P-CAP-28) stay on owned Spaces; only the frozen object kind carries none.

**A provider may always refuse locally.** Its store, its quota, its own refusal list — self-defence, never propagated, and never a revocation: there is no granting side left to revoke, and a local refusal writes no entry anywhere (P-CAP-16's separation, taken to its limit). The polite-peer rule (O18) is the whole of the serving contract.

### Mapping onto today's gates

Under `specs/authorization.md` § "Blob-Level Authorization", a blob fetch is allowed only when the requester holds a projected grant for a share referencing the hash (AUTH-006, AUTH-007): under today's code a frozen holder could fetch nothing, because no grant projection exists for it. The frozen profile therefore lands together with the § 14.7 fetch-rule change (hash-is-capability, invariant R6) — same phase boundary, not a special case. `specs/authorization.md` § "Revocation Boundary" (AUTH-042) carries over in form, not content: enforcement stays per-request and server-side, and no notice channel exists — here because there is nothing left to announce.

## 7. Coverage per piece and the sole-holder alert

"Lives forever" splits hard and soft, as the owner's own boundary states it.

**Hard — the guarantee our software makes and a test can bind:**

1. The artefact never expires and nothing in the protocol can turn it off: verification is offline and permanent, so a holder can always prove the bytes it holds are the genuine `(K, R)` publication.
2. Advertised coverage is **measured**: a holder's node reports, per piece, how many distinct reachable serving holders advertise it.
3. The sole-holder alert fires when a piece's advertised-holder count drops to one, or when the count of full-copy serving holders drops below the configured threshold — the test that sets the default: a controlled swarm where holders abandon one by one and the alert is asserted at each step. The threshold is **to be measured**, not guessed.

**Soft — the tiered goal, with the residue named:** the Space survives while at least one reachable serving holder keeps each piece. The residue, in the owner's own boundary: "the protocol guarantees no expiry and no off switch — exactly what a torrent gives — not physical persistence; a holder may abandon the Space at will and the receipt binds honest clients, not a stranger's disk." A Space whose holders all abandon it is dead, and nothing prevents that. Partial coverage (union below 100%) is a degraded Space: reported, never prevented.

**Mechanics (FRZ-2, proposal).** A coverage exchange inside the fixed holder set, gated by receipts: each participating holder periodically emits a holder-signed report `{holder, root, piece bitmap, serving, issued_at}` over the exchange, and the union of live reports gives the per-piece counts. A piece counts when at least one reachable holder advertises _serving_ it — holding without serving contributes nothing to availability, which is the honest metric. Reports are latest-wins per holder: a holder that stops emitting simply ages out of the union. Silence is counted as nothing — the honest side of the error, since a silent server's piece is only ever missed, never invented; a non-participating holder that still serves is a blind spot (the easier start below), not a non-server. Reports are live for a configured window (a small multiple of the emission interval — the exchange's one clock-dependent parameter). A report is a claim: a holder may advertise pieces it does not hold, so the union measures advertised serving reachability, not verified possession — the residue the shelved proof-of-possession door covers; the alert warns of thinning coverage and never claims "safely seeded" (`idea/backup.md`: the never-list and "a claim to hold is a claim").

```mermaid
flowchart LR
  subgraph SET["fixed holder set - receipt-gated exchange"]
    H1["holder 1<br/>bitmap + serving"] -->|coverage report| U["union view<br/>per-piece holder counts"]
    H2["holder 2<br/>bitmap + serving"] -->|coverage report| U
    H3["holder 3<br/>bitmap, not serving"] -.->|counts nowhere| U
  end
  U -->|piece i: 1 holder| A["sole-holder alert - client"]
  U -->|full copies: N < T| A
  OUT["outsider - no receipt"] -.->|cannot write| U
```

**Privacy.** A report reveals who holds and serves which pieces — acceptable inside the fixed set, whose members already know the set exists; it is the reason the exchange is receipt-gated rather than open to any hash-knower (Q4). Whether `holder` is the NodeId or a per-Space holder key is Q6.

**Measurement surfaces.** Coverage is computed on each holder's node process: its own held set from the blob inventory it already keeps, others' sets from received reports; the sync-status/provider surface is the reporting instrument (the same surface that reports providers and reachability today); the baseline is today's per-Space holder/provider count. Alert thresholds: to be measured by the controlled-abandonment test above, not stated here as numbers.

**Easier start.** The cheap first phase needs no exchange: the same counts are computed over _self plus the serving peers the holder already fetches from_ — reachability data the fetch path produces anyway — giving a sole-holder alert that works before any report exists, with the blind spot named (it sees only its own view). The target adds the receipt-gated report exchange; migration is additive protocol messages only — no data migration, no re-publication, and a holder that never upgrades simply counts itself and its peers forever.

**Growth.** Coverage state is `holder-set size × piece count` — both fixed at publication, so the artefact cannot grow by construction; reports replace rather than accumulate. One actor cannot force unbounded growth: a set member spamming reports is rate-limited inside the exchange, and an outsider has no receipt to write with. The artefact, the receipt set and the reports are the only accumulating objects in this design, and all three are bounded at birth.

## 8. Open doors kept implementable

Both doors are owner-stated, quoted in § 1.1. What follows states the constraints that keep them open; it designs none of them.

- **Piece-granular verification.** A holder must be able to verify any piece it holds against `R` without holding the rest — the manifest's page structure already gives per-subtree Merkle membership, and the artefact must not require assembling the whole to verify a part.
- **Piece-granular fetch and serve.** A fetch is per blob (and per verified range inside a chunked blob); a partial holder serves exactly its held set. Nothing in the receipt, the quota or the coverage report may require a full copy — the quota declares what you hold, not a full-copy duty.
- **Coverage is per piece by construction** (§ 7), so partial holders register naturally rather than as a second-class case.
- **Proof of possession stays implementable.** Ciphertext blobs are range-verifiable (BLAKE3 verified ranges — today's iroh-blobs property), so a later "prove you hold range `r` of hash `h`" layer rides on bytes alone and needs no keys, no new artefact and no format change.
- **The artefact itself transfers in pieces.** Pages are blobs like content, so a peer can carry and serve a subset of the manifest too — the distributed filehost door is kept at the meaning layer, not only at the bytes layer.

Named boundary, so the doors are not conflated: storage pooling (P2) is a separate direction — contributed disk, quotas and accounting — not another name for the partial-holding door (O5 provenance note, #527).

## 9. Publisher-side detach

Named as application work, deliberately not designed here: after release the publisher's node stops being an owner for this Space. The watcher over the source root, the selection machinery and the read-sync loop exist to keep an owned Space current — and a frozen Space never changes, so they have no object left. The work is the local lifecycle operation that tells the node this Space is no longer owned: stop the sync machinery, drop the owner-side projections, and decide what role the publisher's own copy plays.

Today's analogue gives the shape, not the answer: `specs/space-identity.md` § "Space Removal" and § "Space Purge" stop watcher and read-sync, drop blob-share-index and provider entries, write a terminal marker and reclaim blobs while never touching the user's files (SPACE-004…SPACE-011). The detach is that _kind_ of work — a local operation, not a protocol event: nothing is announced, because there is no authority channel left and every holder is already an equal seed. Whether the publisher keeps serving as an ordinary holder, or reclaims the ciphertext while keeping the source files, and whether the `K` private key is destroyed, are the local choices — the defaults are Q2 and Q5.

The honest frame: a frozen Space's publisher does not "go offline" — it stops being special. Whether it stays or leaves is invisible to the protocol by construction, which is the whole point of the profile.

## 10. Open questions

For the owner. Each names a fork the record cannot settle alone; the recommended option is marked.

1. **The artefact's envelope: a distinct `frozen` object kind, or a head carrying a `final` marker?**
   - (a) Distinct kind — **recommended**: a head inherits acceptance rules a frozen Space cannot use (term/seq ordering, equivocation halts, freshness); a distinct kind makes "no successor exists" a type fact, and the verifier shares only the signature-chain and Merkle steps with the owned path.
   - (b) `final` flag on a head — cheaper: reuses the head format verbatim; the cost is that every verifier must special-case `final` and reject successor heads, which keeps head-shaped objects reading as heads — the exact ambiguity the kind exists to remove. (b) also sits against the settled "no head chain at all" (issue #539, 2026-11-19; R8 § 14.2): it survives only if that phrase is read as "no successor heads", which is itself worth the owner's confirmation.

2. **Does the `K` private key die at detach?**
   - (a) Destroy it — **recommended**: nothing post-freeze ever signs under `K` (receipts and the envelope are already issued, and re-publication is a new Space under a new secret), so a surviving `K` can only mint equivocating bundles and forge coverage-plane admissions; destruction — of `K` and of every `K`-certified device key — makes "the set is fixed" and "no equivocation" cryptographic facts rather than promises.
   - (b) Retain it under the seed escrow — keeps a capability with no named use; if it leaks, a stranger mints receipts that open no content but do admit them to the coverage exchange (holder-set metadata) — and signs a second equivocating envelope under the same `K` (§ 3).
   - Named consequence of (a): any future re-identification of this Space is a re-publication — consistent with "no transition", but the owner should confirm he wants no escape hatch.

3. **Does the Space secret join the release bundle?**
   - (a) Epoch key only — **recommended**: the entries already carry every content key, so the secret buys a reader nothing it needs; its only extra power — re-deriving a content key from a plaintext hash forever — makes the residue invariant R5 concedes fully concrete for no gain.
   - (b) Epoch key + secret — the torrent-purist bundle: a holder then re-derives keys without trusting the manifest entries, a use nobody has named; the residue stays inside the set that already reads the plaintext.

4. **Coverage exchange admission: receipt-gated, or open to any hash-knower?**
   - (a) Receipt-gated — **recommended**: "who holds what" is holder-set metadata; an open exchange leaks the fixed set to anyone who can name a hash and contradicts existence privacy; the receipt exists precisely to gate this plane.
   - (b) Open — simpler to join and helps the swarm find itself; the cost is publishing the holder set's existence to every fetcher.

5. **The publisher after detach: an ordinary serving holder, or gone?**
   - (a) Serving holder by default — **recommended**: availability is a structural constant only while holders seed, and the publisher is the cheapest seed there is; staying costs the protocol nothing.
   - (b) Drop the publisher's copy — matches a stricter "the owner is gone" model; buys semantics at the price of the first seed.

6. **Holder identity in receipts: the NodeId, or a per-Space holder key?**
   - (a) NodeId — **recommended for v1**: consistent with the deferred chain-privacy ladder (A6 → L0 today); per-Space keys are the L1 rung and land for every Space kind together.
   - (b) Per-Space holder key — hides cross-Space linkability inside the coverage plane at the cost of a second key per Space; belongs to the L1 decision rather than to this card.
