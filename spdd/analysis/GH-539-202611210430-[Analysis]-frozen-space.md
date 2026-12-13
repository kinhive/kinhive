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
- Readiness: Canvas-ready — the 2026-11-23 owner review settled every § 10 fork, Q3 included (the Space secret does not join the release bundle, § 10), and reshaped the record on three points: the "fixed set" is a declared initial distribution, not a protocol object; the artefact must satisfy the isolated-reshare criterion (§ 3); and a frozen Space has no epochs — the pages' key is the manifest key (§ 5).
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

The 2026-11-23 owner review refines the quoted language on three points; the quotes stay verbatim and the record's own text follows the refined reading:

- **"Under a new secret" is the default, not a requirement.** A frozen re-publication of an owned Space may reuse the owned Space's secret if the owner chooses; doing so hands the frozen Space's readership to everyone the secret already reached, and — because content keys are keyed-convergent — makes identical plaintext yield identical ciphertext across the two publications (the dedup door, § 8).
- **The "fixed set" is a declared initial distribution — possibly empty — not a protocol object.** A frozen Space may be created with zero holders and shared only later; after publication every node keeps its own, always-changeable list of whom it serves, and key material moves holder-to-holder as a bearer artefact (§§ 5–6).
- **"No membership control" names the missing central function, not an absence of control.** Nobody can un-member the swarm — there is no authority left to do it — while each peer's control over whom it itself serves stays total (§ 6).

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
| #308, #212                                               | The pull catalog of offered Spaces and the per-peer content view — the browse-and-pick surface a frozen Space's holders expose to trusted peers (§ 8)                                                                                                        |
| #564                                                     | Proof of possession for held fragments — the shelved door § 8 keeps implementable                                                                                                                                                                            |
| Story 86 — issue #200, Story 91 — issue #205             | Purge consent and peer-side policy for destructive operations — the costs the freeze forgoes                                                                                                                                                                 |
| `specs/authorization.md`, `specs/space-identity.md`      | Today's enforced gates the design maps onto (§ 4, § 6, § 9)                                                                                                                                                                                                  |

## 3. The frozen artefact

**What the genesis root commits to.** A frozen Space is a different object kind, born at publication — not a state an owned Space reaches. Its artefact is one signed, self-verifying bundle:

- **The envelope** — `{space: K, kind: frozen, root: R, issued_at, signature}`. The signature is by `K` itself, over the whole envelope: the artefact carries no issuer chain and no device certificate, because a device identity would name the author (the isolated-reshare criterion below). A `root_i`→`K` certificate may be carried as an optional provenance field — `root_i` is a per-Space seed-derived root that is itself only a pseudonym and names no owner (O15); anything the envelope carries must stay pseudonymous. `kind` is intrinsic: the object type itself says "no successor can ever be valid", so nothing stores a lifecycle state — the Space's shape is a fact of the signed object, not a record anyone keeps. **The envelope carries no listing field:** whether a frozen Space is publicly listed is each holder's decision, and the publisher's wish, if any, travels only beside the artefacts — in the link or message it hands over — and binds no one.
- **The manifest root `R`** — the Merkle root over the page set, exactly the owned-Space manifest structure (R8 § 6.5.3): each entry holds the path (encrypted), the file metadata, the content hash list and the per-version content key.
- **The pages** — encrypted with the single **manifest key** using deterministic SIV-style encryption; each page is itself a content-addressed blob a provider can store and serve without keys. (The owned design calls this key an epoch key; a frozen Space has one key and no epochs, so the word stays where rotation exists — § 5.)
- **The blobs** — chunked-AEAD ciphertext, BLAKE3-content-addressed; a fetcher verifies every range against the hash as it arrives.

Paths live inside the encrypted pages: the storage layer sees ciphertext hashes, sizes and the envelope; the meaning layer (paths, metadata, content keys) opens only with the manifest key — the same two-layer split as the owned design (R8 § 6.5.3), which is what lets pull-only holders seed what they cannot read.

**What a holder verifies, once, offline, before it seeds.**

1. The envelope: the signature verifies under `K` over the whole envelope — `K` is the trust anchor the publication channel already delivered, and there is no chain to walk.
2. The root: every page's hash is covered by `R`.
3. Every blob: its hash names its ciphertext — content addressing makes this free on every verified range read.
4. Readers additionally decrypt each page under the manifest key and check it against `R`; a pull holder stops at step 3.

After that one pass the holder needs no clock, no freshness check and no quorum — there is nothing newer to wait for. The quorum head read (R8 § 14.5, the mechanism behind invariant R9) has no subject here: with one immutable root there is nothing to be stale about, and no equivocation that a second head could carry.

```mermaid
flowchart LR
  ENV["frozen envelope<br/>{K, kind, root R, issued_at}<br/>sig by K"] --> R["manifest root R<br/>Merkle"]
  R --> P["encrypted pages<br/>path_enc, metadata,<br/>hash list, content key"]
  P --> B["ciphertext blobs<br/>BLAKE3-addressed"]
  K["K - the Space's identity<br/>trust anchor"] -->|signs| ENV
  H["holder verifies once, offline"] -.->|1 signature under K| ENV
  H -.->|2 Merkle membership| P
  H -.->|3 hash = ciphertext| B
  H -.->|4 manifest key, readers only| P
```

**The equivocation residual.** If two frozen bundles ever exist under one `K` — the publisher signed twice, `K` leaked before destruction, or `K` was never destroyed at all (the malicious-publisher case, § 10 Q2) — they are two publications, not two versions. The receipt binds `root` (§ 4), so membership is in the `(K, root)` pair, not in `K` alone; a holder treats a second bundle under the same `K` as a different Space sharing an identity key — detectable, reportable, never merged.

**The isolated-reshare criterion.** What is served — the envelope, the pages, the blobs — is byte-identical at every holder, and nothing in it names an author: `K` is a pseudonym, there is no issuer chain, and the per-holder receipts are control-plane objects that never travel with the bytes. The bound the owner set: a peer that sees the same frozen Space at two different holders cannot tell which of them published it, or whether either did. The leak left standing is timing — who served it first — and the artefact does not defend it.

**Easier start.** The artefact is the immortality analysis's Option B with its head slot closed: the cheap first phase is the export/verify tooling — a signed bundle plus a verifier — which proves the format and the verification path before the born-frozen creation path exists. The cheap phase costs only the tooling; migration to the target costs holders nothing (verified bytes do not change) and the publisher only the new creation path — an exported bundle is not a frozen Space and cannot become one, because freezing is a birth property, not a state.

## 4. The termless receipt

**Format (FRZ-1, proposal).**

| Field        | Contents                                                                                                  |
| ------------ | --------------------------------------------------------------------------------------------------------- |
| `version`    | format version                                                                                            |
| `space`      | `K`                                                                                                       |
| `root`       | `R` — the publication the grant belongs to                                                                |
| `holder`     | the holder's identity — NodeId (Q6 answered (a); a per-Space key lands with the L1 rung for all kinds)    |
| `rights`     | Fetch always (Serve implied, the holder's own switch); Read when key material was released to this holder |
| `receipt_id` | unique id                                                                                                 |
| `issued_at`  | publication timestamp                                                                                     |
| `signature`  | by `K` — the artefact names no device (§ 3)                                                               |

The termlessness is **structural**: the object carries no expiry, no window, no renewal policy and no line id — there is no field that can lapse. This is the deliberate inversion of P-CAP-24's "no capability is ever issued without an expiry", and its scope is stated: that inversion holds for frozen grants only; owned Spaces keep every window, line, dormancy and extension rule (P-CAP-24…P-CAP-29) unchanged. The same scoping applies to the rest of the renewal machinery — "The renewal machinery disappears — renew-by-any-holder, horizons, post-freeze grace" — for frozen Spaces only.

**What it binds.** `(K, R)` — the specific publication — and a holder identity (§ 10 Q6). Verification is offline against `K`: the signature verifies under `K`, and nothing else must ever be consulted — no expiry (there is none), no deny list (there is none, § 6), no window, no grant log, no freshness. That is the difference from an owned-Space capability, which also verifies offline but then must be checked against expiry and the deny list.

**The holder's informed consent at accept.** The holder signs a **local** acceptance record — the lease's descendant with the refresh removed: `{receipt_id, accepted_at, quota_bytes, serving: on|off}`. Informed means the client states plainly at accept time: this grant never expires; the publisher cannot revoke it; nobody can purge the content; what you hold and serve is bounded only by your own quota. The record is a fact, not a state machine: consent is the absence of a local abandon, which needs no object of its own — a holder that abandons the Space drops the record, and whether it also frees the bytes is its own storage decision (O9b's rule carries over: nothing about an ended holding deletes the copy by itself). The delivery direction is compatible with `idea/backup.md`'s "a backup is offered, not asked for": the declared initial set — possibly empty — is named at creation and the acceptance record is the holder's consent, either way; a holder that arrives later by bearer hand-over accepts the same terms, with the record binding `(K, R)` directly when no receipt exists.

**Its own quota.** The quota declaration is the Store contract's descendant with no counterparty (P-CAP-10): a self-minted bound on bytes stored and served, accounted locally and verified by no one. A holder that misreports its quota fools only its own accounting — enforcement is the serving side's self-defence (O18), never a second permission.

**Where the receipt is checked.** Only on the holder-set control plane: admission to the coverage exchange (§ 7) and, if a later door wants it, proof of membership in the declared holder set. It is never presented on the bytes plane — a fetch carries no receipt, because the hash is the capability (§ 6). Presentation is rare by construction, so the check never sits on a hot path.

**Growth.** The receipt set is bounded by minting, not by declaration: receipts are signed under `K` — the publisher mints the declared set at publication and may mint more while `K` survives — so after `K` is destroyed no new receipt can ever exist, and a surviving `K` is the only way to forge one (§ 10, Q2). The bearer-holder set is unbounded by design: joining at the bytes layer needs no receipt (§ 5). The holder-side acceptance record is one local row, pruned when the holder abandons the Space. No actor can force growth of the receipt set except the `K` holder, and outsiders hold no `K`-signed receipts to replay.

### Mapping onto today's gates

`specs/authorization.md` § "Entitlement Model" gives today's grant object: entitlements with `max_uses`, expiry and a sweep that cascades revocation (AUTH-004, AUTH-011). A frozen receipt is not an entitlement — there is no deadline for a sweep to enforce and no revocation to cascade — so it lands as a different object kind, not as an entitlement with `expiry = null`; storing the latter would import the lifecycle matrix the decision removed. The initial-set delivery at publication is an issuance event like a grant, and it is the last grant-shaped event the Space ever has — later key hand-overs are bearer transfers, not grants.

## 5. Key release

**To the declared set, at publication — and the set may be empty.** The publisher names an initial holder set when the frozen Space is created; the empty set is a first-class path — create the Space, share it later. At publication each declared holder receives its receipt, and each holder whose rights include Read additionally receives the manifest key wrapped to a holder-bound session — the K1 analogue (R8 § 6.5.4), trivially online because the publisher is present by definition. K2's pre-sealed envelopes are unneeded: release happens once, to a set the publisher knows, while it is still present. After publication the set is nobody's to fix: key material moves holder-to-holder as a bearer artefact (§ 6's subject, not a protocol path), and whom a node serves is its own list, grown or shrunk at will. A latecomer needs no mint — the bytes and the manifest key are bearer material — and receives a receipt only if `K` still survives to sign one (§ 10, Q2); without one it holds, reads and serves like any other holder, and simply does not enter the coverage exchange (§ 7). The declared set receives its receipt and key by direct release rather than through a link, so no holder in it receives a publisher's listing wish at all — consistent with the envelope carrying none.

**One key, no epochs.** "Epoch" is owned-Space vocabulary: an epoch exists so a revocation can rotate it (P-CAP-07), and a frozen Space has no sequencing and no revocation, so there is exactly one manifest key and nothing to count — rotation has no trigger, and P-CAP-07 and P-CAP-23's retention rule keep their scope on owned Spaces. The release bundle a reader holds is therefore final in both senses: `{receipt, manifest key}` opens the manifest, and the manifest's entries carry every content key.

**Secret state.** The Space secret does not join the release bundle (§ 10 Q3, answered (a)). The bundle is the manifest key alone: the entries already carry the content keys, so the secret buys a reader nothing it needs — its only extra power is arithmetic re-derivation from a plaintext hash, which is the residue invariant R5 already concedes and which, because a frozen Space has no rotation, would be permanent for every holder. The publisher's own copy of the secret is the only one outside the read set; its fate at detach is § 9 work (Q2 settles `K` only).

**Publisher-side key state after release** belongs to the detach (§ 9) and to Q2: whether the `K` private key — the only mint material a frozen Space has, since the artefact signs under `K` and certifies no devices — and the publisher's own copies of the manifest key and secret are destroyed as part of it.

```mermaid
sequenceDiagram
  participant P as Publisher (holds K while it survives)
  participant H as Holders - declared set, grows by reshare
  participant B as Bytes plane - any holder, any provider
  P->>P: publish frozen envelope {K, root R} signed by K
  loop each holder in the declared set
    P->>H: receipt {K, R, holder, rights} - termless, signed by K
    opt rights include Read
      P->>H: manifest key wrapped to holder-bound session
    end
  end
  Note over P: detach - local only (§ 9)
  H->>H: verify once, offline - then equal seeds
  H->>B: serve ciphertext - hash is the capability
```

## 6. The confidentiality boundary

**Post-freeze keys are bearer artefacts.** `{ciphertext}` fetches and serves; `{ciphertext + manifest key}` reads everything. Holder binding does not survive on the wire because no verifier role remains that could check it — the declared set is the distribution at publication, not a boundary that holds afterwards. This is the price named, not hidden: no membership control once a key is out. A leaked key leaks the Space permanently and irreversibly, and a key passed on deliberately is indistinguishable from a leak — both are accepted consequences of termless bearer material, and the honest statement is that confidentiality equals the secrecy of the bundle times the discretion of every holder who ever held it.

**The receipt binds consent, not access.** An honest client consults the receipt to decide its own behaviour — hold, serve, decrypt, join the coverage exchange — and the acceptance record is what tells it the grant is real and standing. A hostile fork needs nothing: re-serving bytes is not something the protocol can prevent, which the idea layer already accepts ("an onward recipient gains bytes, not keys" — and a recipient who also obtained keys has the whole of it, which is the same boundary stated from the other side).

**No deny list.** The frozen artefact carries no `denied` register and nobody can ever publish one: there is no sequencer, and a `K`-signed deny list is exactly the post-freeze authority the decision removes. The owned-Space fetch rule — serve unless the requester's NodeId is on the newest held head's deny list (R8 § 14.7) — therefore has no register to consult here, and the frozen fetch rule reduces to: **serve if you hold the hash and your own policy allows** (quota, per-NodeId rate limits, a local refusal). Scope of the retirement: the deny list and its rules (P-CAP-13, P-CAP-22, P-CAP-28) stay on owned Spaces; only the frozen object kind carries none.

**A provider may always refuse locally.** Its store, its quota, its own refusal list — self-defence, never propagated, and never a revocation: there is no granting side left to revoke, and a local refusal writes no entry anywhere (P-CAP-16's separation, taken to its limit). The polite-peer rule (O18) is the whole of the serving contract. That is also the positive side of "no membership control": what is gone is the central function — nobody can un-member the swarm — while each node's say over whom it itself serves stays total, a local list grown, shrunk or emptied at will.

### Mapping onto today's gates

Under `specs/authorization.md` § "Blob-Level Authorization", a blob fetch is allowed only when the requester holds a projected grant for a share referencing the hash (AUTH-006, AUTH-007): under today's code a frozen holder could fetch nothing, because no grant projection exists for it. The frozen profile therefore lands together with the § 14.7 fetch-rule change (hash-is-capability, invariant R6) — same phase boundary, not a special case. `specs/authorization.md` § "Revocation Boundary" (AUTH-042) carries over in form, not content: enforcement stays per-request and server-side, and no notice channel exists — here because there is nothing left to announce.

## 7. Coverage per piece and the sole-holder alert

"Lives forever" splits hard and soft, as the owner's own boundary states it.

**Hard — the guarantee our software makes and a test can bind:**

1. The artefact never expires and nothing in the protocol can turn it off: verification is offline and permanent, so a holder can always prove the bytes it holds are the genuine `(K, R)` publication.
2. Advertised coverage is **measured**: a holder's node reports, per piece, how many distinct reachable serving holders advertise it.
3. The sole-holder alert fires when a piece's advertised-holder count drops to one, or when the count of full-copy serving holders drops below the configured threshold — the test that sets the default: a controlled swarm where holders abandon one by one and the alert is asserted at each step. The threshold is **to be measured**, not guessed.

**Soft — the tiered goal, with the residue named:** the Space survives while at least one reachable serving holder keeps each piece. The residue, in the owner's own boundary: "the protocol guarantees no expiry and no off switch — exactly what a torrent gives — not physical persistence; a holder may abandon the Space at will and the receipt binds honest clients, not a stranger's disk." A Space whose holders all abandon it is dead, and nothing prevents that. Partial coverage (union below 100%) is a degraded Space: reported, never prevented.

**Mechanics (FRZ-2, proposal).** A coverage exchange inside the receipt set, gated by receipts: each participating holder periodically emits a holder-signed report `{holder, root, piece bitmap, serving, issued_at}` over the exchange, and the union of live reports gives the per-piece counts. A piece counts when at least one reachable holder advertises _serving_ it — holding without serving contributes nothing to availability, which is the honest metric. Reports are latest-wins per holder: a holder that stops emitting simply ages out of the union. Silence is counted as nothing — the honest side of the error, since a silent server's piece is only ever missed, never invented; a non-participating holder that still serves is a blind spot (the easier start below), not a non-server. Reports are live for a configured window (a small multiple of the emission interval — the exchange's one clock-dependent parameter). A report is a claim: a holder may advertise pieces it does not hold, so the union measures advertised serving reachability, not verified possession — the residue the shelved proof-of-possession door covers; the alert warns of thinning coverage and never claims "safely seeded" (`idea/backup.md`: the never-list and "a claim to hold is a claim").

```mermaid
flowchart LR
  subgraph SET["receipt set - receipt-gated exchange"]
    H1["holder 1<br/>bitmap + serving"] -->|coverage report| U["union view<br/>per-piece holder counts"]
    H2["holder 2<br/>bitmap + serving"] -->|coverage report| U
    H3["holder 3<br/>bitmap, not serving"] -.->|counts nowhere| U
  end
  U -->|piece i: 1 holder| A["sole-holder alert - client"]
  U -->|full copies: N < T| A
  OUT["outsider - no receipt"] -.->|cannot write| U
```

**Privacy.** A report reveals who holds and serves which pieces — acceptable inside the receipt set, whose members already know the set exists; it is the reason the exchange is receipt-gated rather than open to any hash-knower (Q4, answered (a)). `holder` is the NodeId by Q6's pick; a bearer holder without a receipt takes no part — it is the named blind spot, not a counted node.

**Measurement surfaces.** Coverage is computed on each holder's node process: its own held set from the blob inventory it already keeps, others' sets from received reports; the sync-status/provider surface is the reporting instrument (the same surface that reports providers and reachability today); the baseline is today's per-Space holder/provider count. Alert thresholds: to be measured by the controlled-abandonment test above, not stated here as numbers.

**Easier start.** The cheap first phase needs no exchange: the same counts are computed over _self plus the serving peers the holder already fetches from_ — reachability data the fetch path produces anyway — giving a sole-holder alert that works before any report exists, with the blind spot named (it sees only its own view). The target adds the receipt-gated report exchange; migration is additive protocol messages only — no data migration, no re-publication, and a holder that never upgrades simply counts itself and its peers forever.

**Growth.** Coverage state is `receipt-set size × piece count`: the piece count is fixed at publication, the receipt set is bounded by minting (§ 4), and reports replace rather than accumulate. One actor cannot force unbounded growth: a set member spamming reports is rate-limited inside the exchange, and an outsider has no receipt to write with. The artefact, the receipt set and the reports are the only accumulating objects in this design — the first two bounded by minting, the third by replacement.

## 8. Open doors kept implementable

The doors below are owner-stated — the first two quoted in § 1.1, the rest added by the 2026-11-23 review. What follows states the constraints that keep them open; it designs none of them.

- **Piece-granular verification.** A holder must be able to verify any piece it holds against `R` without holding the rest — the manifest's page structure already gives per-subtree Merkle membership, and the artefact must not require assembling the whole to verify a part.
- **Piece-granular fetch and serve.** A fetch is per blob (and per verified range inside a chunked blob); a partial holder serves exactly its held set. Nothing in the receipt, the quota or the coverage report may require a full copy — the quota declares what you hold, not a full-copy duty.
- **Coverage is per piece by construction** (§ 7), so partial holders register naturally rather than as a second-class case.
- **Proof of possession stays implementable.** Ciphertext blobs are range-verifiable (BLAKE3 verified ranges — today's iroh-blobs property), so a later "prove you hold range `r` of hash `h`" layer rides on bytes alone and needs no keys, no new artefact and no format change.
- **The artefact itself transfers in pieces.** Pages are blobs like content, so a peer can carry and serve a subset of the manifest too — the distributed filehost door is kept at the meaning layer, not only at the bytes layer.
- **Declared-successor re-publication** — the mutable-torrent direction, for its own analysis card (none exists yet). Any peer may publish modified content as a new frozen Space that declares `(K, R)` its predecessor; a holder that trusts the re-publisher may accept the declaration as an upgrade and move its subscription across. Lineage is a client-side hint plus a local trust decision, never a protocol fact: to anyone who does not trust the re-publisher the successor field is uninterpreted metadata and the new Space is simply a new Space. Nothing here forecloses it — the kind's "no successor can ever be valid" binds only inside one `K`, and a declaration can live next to the artefact rather than in it.
- **Cross-Space content dedup at the local store** — nice-to-have, for a deferred analysis card (none exists yet). A peer holding the same file under several Spaces may keep one plaintext copy and hardlink the rest — a local storage concern that needs no protocol shape. The ciphertext layer gets it for free only when two publications share a secret: content keys are keyed-convergent (`KDF(Space secret, plaintext hash)`, R8 § 14.4), so identical plaintext then yields identical ciphertext and the blobs dedup by their own hashes.
- **Browsing a peer's frozen Spaces is the pull catalog (#308) plus the per-peer content view (#212).** A trusted peer asks which Spaces it is offered and picks which to fetch; for a frozen Space the "offer" is the serving node's local serve-list entry and the payload is the bearer bundle — no mint, no `K` involvement — so the door survives `K`'s destruction. A provider record published for such a Space is signed by the serving node's own endpoint key (consolidation § 7.9); none is published in v1.

Named boundary, so the doors are not conflated: storage pooling (P2) is a separate direction — contributed disk, quotas and accounting — not another name for the partial-holding door (O5 provenance note, #527).

## 9. Publisher-side detach

Named as application work, deliberately not designed here: after release the publisher's node stops being an owner for this Space. The watcher over the source root, the selection machinery and the read-sync loop exist to keep an owned Space current — and a frozen Space never changes, so they have no object left. The work is the local lifecycle operation that tells the node this Space is no longer owned: stop the sync machinery, drop the owner-side projections, and decide what role the publisher's own copy plays.

Today's analogue gives the shape, not the answer: `specs/space-identity.md` § "Space Removal" and § "Space Purge" stop watcher and read-sync, drop blob-share-index and provider entries, write a terminal marker and reclaim blobs while never touching the user's files (SPACE-004…SPACE-011). The detach is that _kind_ of work — a local operation, not a protocol event: nothing is announced, because there is no authority channel left and every holder is already an equal seed. Whether the publisher keeps serving as an ordinary holder, or reclaims the ciphertext while keeping the source files, and whether the `K` private key is destroyed, are the local choices — the picks are made (§ 10): `K` is destroyed at detach, and the publisher's node stays an ordinary serving holder by default, silently, with ordinary per-Space removal as the way out.

The honest frame: a frozen Space's publisher does not "go offline" — it stops being special. Whether it stays or leaves is invisible to the protocol by construction, which is the whole point of the profile.

## 10. Open questions — owner picks (review 2026-11-23)

The forks the record could not settle alone. The owner's picks are recorded inline; every fork is answered.

1. **The artefact's envelope: a distinct `frozen` object kind, or a head carrying a `final` marker?** — **Answered: (a), a distinct kind.** A head inherits acceptance rules a frozen Space cannot use (term/seq ordering, equivocation halts, freshness); a distinct kind makes "no successor exists" a type fact, and the verifier shares only the signature and Merkle steps with the owned path.
   - (b) `final` flag on a head — rejected: it kept head-shaped objects reading as heads and sat against the settled "no head chain at all" (issue #539, 2026-11-19; R8 § 14.2).

2. **Does the `K` private key die at detach?** — **Answered: (a), destroyed — with the owner's caveat.** Nothing post-freeze ever signs under `K` (receipts and the envelope are already issued, and re-publication is a new Space), so a surviving `K` can only mint equivocating bundles and forge coverage-plane admissions; destruction makes "the receipt set is closed" and "no equivocation" cryptographic facts rather than promises — **for an honest publisher**.
   - The caveat the owner named: a malicious publisher may simply not destroy `K`, and no one can verify destruction. The design therefore does not rest safety on it — a second bundle under one `K` is detectable equivocation, treated as a different Space sharing an identity key (§ 3), never merged, and a receipt minted by a surviving `K` is an indistinguishable forgery: receipt-gating is honest-client machinery, not a wall.
   - (b) Retain it under the seed escrow — rejected: a capability with no named use whose leak mints forgeries and equivocating envelopes.
   - Named consequence of (a): any future re-identification of this Space is a re-publication, and no fresh receipts can ever be minted — later joiners arrive as bearer holders outside the coverage exchange (§ 5).

3. **Does the Space secret join the release bundle?** — **Answered: (a), the manifest key only.** With the epoch misnomer removed (the key is the manifest key, § 5) the entries already carry every content key, so the secret buys a reader nothing it needs; its only extra power — re-deriving a content key from a plaintext hash — is the residue invariant R5 already concedes, and with no epoch to rotate it would be permanent for every holder rather than bounded as it is in an owned Space. It also widens the content oracle: a holder with the secret and a guessed plaintext can name a ciphertext hash and probe any publication that reuses the secret (§ 1.1), which is the equality oracle M1a keeps out of the blob store. Same-secret re-publication stays the publisher's choice at publication and needs no secret in the bundle: identical plaintext already yields identical ciphertext and one blob.
   - (b) Manifest key + secret — rejected: a capability with no named use; it makes the R5 residue permanent and hands every reader an oracle over same-secret publications. Its one live use — a holder re-publishing a successor with ciphertext dedup — belongs to the declared-successor door (§ 8), which can reopen the bundle as a versioned decision if that door is designed.
   - Named residual: the publisher's own copy of the secret is the only one outside the read set; whether the detach destroys it is § 9 work — Q2 settles `K` only.

4. **Coverage exchange admission: receipt-gated, or open to any hash-knower?** — **Answered: (a), receipt-gated.** Everything between trusted peers only, as everything in kinhive: "who holds what" is holder-set metadata, and an open exchange leaks the receipt set's existence to anyone who can name a hash. An optional open-exchange mode is not forbidden by this record — the default stays safe.
   - (b) Open — rejected as the default.

5. **The publisher after detach: an ordinary serving holder, or gone?** — **Answered: (a), and silently.** The publisher's node becomes an ordinary serving holder by default without being asked — availability is a structural constant only while holders seed, and the publisher is the cheapest seed there is; a user that wants it gone removes the Space exactly as it removes any other Space (SPACE-004's local path).
   - (b) Drop the publisher's copy — rejected as the default.

6. **Holder identity in receipts: the NodeId, or a per-Space holder key?** — **Answered: (a), inferred from the other picks** (flag if the inference is wrong). The coverage exchange is trusted-only by Q4's answer, so NodeId-bearing receipts and reports stay inside a set that is trusted anyway; per-Space holder keys remain the L1 rung of the chain-privacy ladder and land for every Space kind together, not in this card.
   - (b) Per-Space holder key — deferred to the L1 decision.
