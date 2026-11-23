# Analysis: Declared-successor re-publication of a frozen Space — lineage as a local trust overlay

| Field      | Value                                                                                                                                                                      |
| ---------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| ID         | GGQPA-XXX-202611230200                                                                                                                                                     |
| Date       | 2026-11-23                                                                                                                                                                 |
| Type       | Analysis — design record only (docs, no code, no `specs/` rules, nothing compiles)                                                                                         |
| Title      | Declared-successor re-publication of a frozen Space — lineage as a local trust overlay                                                                                     |
| Status     | Active — a draft for owner review, not a settled spec                                                                                                                      |
| Stacked on | the GH-539 record § 8 (PR #568, in review), R8 (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`, PR #523), the idea layer (#527, #556, #562) |

## Status

- State: Active
- Readiness: not Canvas-ready — the owner has not picked a direction for this door; the record maps the option space and states a recommendation (§ 8). If the direction is accepted this record supersedes the § 8 door bullet of the GH-539 record rather than sitting beside it.
- Source: owner review comment on PR #568 (`#discussion_r4660883891`); the door text was staged in the GH-539 record § 8 bullet "Declared-successor re-publication".

## 1. Business input

The owner's comment, verbatim (PR #568 review, `#discussion_r4660883891`):

> Rozważam na kiedyś: możliwość czegoś w stylu "mutable torrents", ale jeszcze nie jestem pewny podejścia. Do osobnej kartki do analizy (jeśli już mam na to kartkę to tam dołóż): może warto by było dorobić kiedyś możliwość "podbijania wersji" frozen space, tj. dajmy na to, że któryś peer poprawi literówki w danym frozen space i chcę zrobić re-publish ze wskazaniem, że jego frozen space jest następcą jakiegoś innego. Ufający mu mogliby wtedy zaakceptować to jako upgrade i podmienić swoją subskrypcję starego frozen space na ten deklarowany przez kogoś zaufanego jako nowsza wersja.

In short: a "mutable torrents" direction is being considered — a peer that fixes typos (or makes any edit) in a frozen Space's content re-publishes it as a new frozen Space that names the old publication its predecessor; holders who trust the re-publisher could accept that declaration as an upgrade and move their subscription of the old frozen Space onto the declared-newer one. The approach is explicitly undecided; this record maps it.

### 1.1 The six questions the card sets

1. What identifies a successor — the `(K, R)` pair, a signed declaration, or both — and where the declaration lives (artefact-adjacent metadata vs inside the new Space).
2. How a subscriber moves across without a window of no availability, and whether it may hold both versions meanwhile.
3. What a holder who does not trust the re-publisher sees, and whether the declaration can be abused to make a stranger's Space look endorsed.
4. Attack surface: a malicious successor claiming a trusted predecessor (typosquatting on lineage), a rollback to an older valid successor, two competing successors of one predecessor — which are protocol-visible and which stay a local trust problem.
5. Whether any freeze invariant breaks; the claim "no successor can ever be valid" is said to bind only inside one `K` — checked against the artefact and the receipt format.
6. Storage: a holder keeping both versions doubles the cost; whether accepting an upgrade permits dropping the old ciphertext, and how that interacts with the per-Space dedup door.

### 1.2 Scope map and prohibitions

One named section per scope item: § 3 covers identity, artefact and receipt as they exist; § 4 holding, serving and storage as they exist; § 5 the mechanism's concepts; § 6 the options; § 7 the risks and gaps; § 8 the recommendation.

This card must not: edit `specs/`, write code or an implementation plan, or coin normative IDs — its own proposal rows are prefixed `SUC-*` and are not normative until a story promotes them. It does not amend the GH-539 record's § 8 text: if the direction lands, this record supersedes that bullet rather than revising it in place. It is non-normative by declaration — a design record for the owner's pick, not a spec.

## 2. Linked work

| Item                                                                                                                                                                                                                                                         | Relevance                                                                                                                                                                                                                                                          |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| GH-539 frozen-Space record (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md`, lands via PR #568)                                                                                                                                               | The artefact, receipt, key-release and coverage shapes this record builds on (§§ 3–7 there); its § 8 "Declared-successor re-publication" bullet is the door this record expands                                                                                    |
| [PR #568](https://github.com/kinhive/kinhive/pull/568)                                                                                                                                                                                                       | The review thread this card was opened from                                                                                                                                                                                                                        |
| R8 (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`)                                                                                                                                                                           | `K` identity (§ 14.1); keyed-convergent content keys and the three dedup levels, § 14.4 (`:3252`); quorum head read § 14.5 (`:3268`); invariant rows R5 `:3288`, R6 `:3289`, R8 `:3291`, R9 `:3292`, M1a `:3294`, R13 `:3297`; hash-is-capability § 14.7 (`:3305`) |
| `idea/protocol.md`, `idea/app.md`, `idea/read.md` ([#527](https://github.com/kinhive/kinhive/issues/527)), `idea/write.md` ([#556](https://github.com/kinhive/kinhive/issues/556)), `idea/backup.md` ([#562](https://github.com/kinhive/kinhive/issues/562)) | The base statements a successor must not contradict — "a frozen Space never changes; publishing new content means a new Space" is the ground this mechanism stands on, not a rule it bends                                                                         |
| [#564](https://github.com/kinhive/kinhive/issues/564)                                                                                                                                                                                                        | Proof of possession — the shelved door whose verifier shape the optional readership evidence resembles (membership evidence, not trust)                                                                                                                            |
| [#308](https://github.com/kinhive/kinhive/issues/308), [#212](https://github.com/kinhive/kinhive/issues/212)                                                                                                                                                 | The pull catalog and the per-peer content view — the discovery channel a successor declaration rides                                                                                                                                                               |
| `specs/authorization.md`, `specs/space-identity.md`                                                                                                                                                                                                          | Today's enforced gates the trust and storage mechanics map onto (§ 4)                                                                                                                                                                                              |

## 3. Current model — identity, artefact, receipt

No frozen kind exists in code today; the frozen object lives in the design layer (the GH-539 record). Both layers matter here: the substrate is what any successor mechanism lands on, and the artefact is what the declaration must fit without breaking.

**Today's substrate.** `SpaceId` is a stable 32-byte identity matching `iroh_docs::NamespaceId` (`packages/protocol/src/id.rs:14`, hex `Display` at `:30`), bridged by `packages/backend/src/doc_keys.rs:55`. A Space is a mutable iroh-docs document plus BLAKE3 content-addressed blobs (`packages/backend/src/domain/space.rs:22-34`) — "a torrent, but mutable and permission-gated" (`packages/backend/src/domain/space.rs:9-11`), with `SpaceId` stable across every mutation. Today's code encrypts nothing: ciphertext exists only in the design layer, so every statement below about keys, envelopes and receipts is design-layer until a story lands it.

**The design-layer frozen artefact** (GH-539 §§ 3–5, cited by section). A frozen Space's artefact is one signed, self-verifying bundle: an envelope `{space: K, kind: frozen, root: R, issued_at, signature}` signed by `K` itself — no issuer chain and no device certificate, because the isolated-reshare criterion forbids naming an author. `kind` is intrinsic: the object type itself asserts "no successor can ever be valid" _inside one `K`_. The manifest root `R` Merkle-covers the encrypted pages; blobs are chunked-AEAD ciphertext under BLAKE3 addresses. The termless receipt binds `(K, R)` plus a holder identity and verifies offline against `K` — nothing else is ever consulted: no expiry, no deny list, no freshness. The equivocation residual completes the boundary: a second bundle under the same `K` is a different Space sharing an identity key — detectable, reportable, never merged — because membership lives in the `(K, R)` pair, not in `K` alone.

The pivot: the successor mechanism touches none of this. The predecessor's envelope, root and receipts stay untouched by construction; the only object the mechanism adds is a claim carried by the _new_ Space.

## 4. Current model — holding, serving, storage

**What a "subscription" is today.** Joining a Space imports its doc replica and starts live sync (`packages/backend/src/services/join_service.rs:284`), emits per-Space trust grants for the providers (`packages/backend/src/services/join_service.rs:541`), stages only `meta:` entries through the docs downloader while file bytes come from the trust-filtered multi-source path (`packages/backend/src/services/join_service.rs:267`, `packages/backend/src/sync/multi_source_download.rs:186`, provider filtering at `packages/backend/src/sync/content_discovery.rs:49` and `:108`), and materialises a mirror under a per-Space root (`packages/backend/src/store/mirror_state/mod.rs:101`, `packages/backend/src/services/share_service/mirror_sync.rs:56`). For a frozen Space the holding is simpler — artefact plus pages plus blobs plus a local serve-list entry — but the shape of "move a subscription" is the same: it is a join, not a transfer.

**The fetch gate.** Deny-by-default: a hash must be tracked by a share's manifest _and_ the requester must hold a projected grant for a share referencing it (`specs/authorization.md:57-58`, `packages/backend/src/blob_auth.rs:356`), whole-blob only (`specs/authorization.md:62`), with equal-work refusals (`specs/authorization.md:63`). The frozen profile replaces this with hash-is-capability (R6, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3289`): a frozen holder serves if it holds the hash and its own policy allows. Serving refusal stays local and per-request (`specs/authorization.md:230`, AUTH-042); no notice channel exists anywhere in the model.

**Removal and storage.** `remove_share` (`packages/backend/src/services/share_service/lifecycle.rs:126`) releases the node's own storage: mirror state, joined ticket and the document itself (`packages/backend/src/services/share_service/lifecycle.rs:315`); removal persists across restart and is terminal for the namespace (`specs/space-identity.md:98`, `:116`). Every hash the Space referenced becomes a reclamation candidate (`specs/space-identity.md:100`), and the store deletes exactly those hashes no surviving Space references — a hash shared with a surviving Space stays (`specs/space-identity.md:118`; candidates captured by `packages/backend/src/services/blob_reclaim.rs:228`, staged at `:262`, async with persisted state per `:120`). Purging a joined Space additionally deletes its mirror files (`specs/space-identity.md:110`). All of it is local: a removal announces nothing and deletes nothing on other peers (`specs/space-identity.md:114`).

**Trust.** Directional and per-Space: `TrustGrant {can_discover, can_sync_from}` names exactly one Space (`specs/authorization.md:324-330`), may be granted manually without an active share relationship (`specs/authorization.md:348`), and never evaluates over a set that can grow (`specs/authorization.md:351`); grants surface in `/api/peers` (`specs/authorization.md:349`) and are managed through the trust API surface (`specs/authorization.md:366`, `packages/backend/src/services/trust_service.rs:99`). There is no peer-wide trust object: "I trust this re-publisher" can today be expressed only as a grant on a specific Space — for this mechanism the natural anchor is a grant naming the _predecessor_ Space, and the absence of a wider trust primitive is a named gap (§ 7).

**Dedup reality.** The blob store is content-addressed: identical ciphertext under two Spaces is already one blob, and the "no surviving Space references" rule above is a refcount over it. What dedups is bounded by the content keys: keyed-convergent derivation (`KDF(Space secret, plaintext hash)`, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3252`) means identical plaintext yields identical ciphertext only inside one secret's domain — so cross-Space ciphertext dedup exists only when the two Spaces share a secret, while download-level and materialised-file dedup work for any reader who can compare plaintext hashes (R13, `:3297`).

## 5. Concepts

**Successor declaration (SUC-1, proposal).** An optional `predecessor` field inside the successor's own envelope: `{space: K_pred, root: R_pred}`, plus an optional `pred_read_evidence` tag, covered by the `K'` signature like every other field. Three things stay separate: the `(K_pred, R_pred)` pair _identifies_ the predecessor publication; the `K'` signature _binds the claim to the successor object_ — anyone may mint a claim, but nobody can attach one to, or strip one from, an existing artefact without re-signing a different envelope; and _trust attaches to the peer that delivered the artefact_, recorded locally. The envelope carries no re-publisher identity: the isolated-reshare criterion forbids naming an author, a NodeId inside the object would break it, and the serving peer is how frozen material propagates anyway — bearer hand-over all the way down.

**Lineage.** Successive declarations form a per-holder DAG of claims. Forks are possible, no total order exists, and `issued_at` inside an envelope is a hint, not an ordering. Which claims a holder accepted is local state — there is no chain to be "on".

**Upgrade acceptance (SUC-2, proposal).** A local overlay decision per claim: accept, decline, ignore. Acceptance creates an ordinary holding of the successor plus a local `pred → succ` link; what happens to the old holding is a separate decision (§ 6, option E). Declining leaves the successor as "a new Space someone offered"; ignoring leaves it unseen. Nothing about acceptance is transmitted — it shares the fate of every local decision in this model (removal's silence, `specs/space-identity.md:114`, is the precedent).

**The move has no window.** Holding old and new are independent objects: the holder obtains the successor bundle through the same bearer channels as any frozen Space, verifies it once offline — envelope signature under `K'`, page coverage under `R'`, optional evidence check — and serves it, all while still serving the predecessor. The atomic step is a local pointer flip, not a network event, so no availability gap exists by construction. A holder may keep both forever; the cost is storage (§ 7, § 8).

**Readership evidence (SUC-3, proposal, optional).** A tag bound to the predecessor's manifest key, verifiable only by nodes that can already read the predecessor — it proves "the claim's author could read `(K, R)`". That is membership evidence, not trustworthiness: the manifest key is a bearer artefact, so anyone who received it produces the same proof. Its value is a free spam bound — a claim minted outside the predecessor's readership fails the check — and nothing more.

**Secret lineage (SUC-4, proposal).** The re-publisher chooses the successor's Space secret. Reusing the predecessor's secret is right when the intended readership carries over — the typo-fix case — and is the only choice that yields ciphertext dedup, because keyed-convergent keys then give unchanged files identical ciphertext and hash across the two publications. A fresh secret is right when the successor wants a different readership; it forfeits ciphertext dedup and doubles unchanged content in the blob store, while reader-level dedup at the download and materialised-file levels still works. The record treats this as the re-publisher's trade-off with guidance, not a rule.

**Upgrade transparency (SUC-5, proposal).** A reader of both manifests computes the exact per-file change set from the plaintext hashes (R13, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3297`): the client can display "what this successor changes" before the user accepts — the honest-UI counterpart of the claim, where the declaration is a hint and the manifest diff is the check. A fetch-only holder can do neither; it accepts on trust alone or not at all.

```mermaid
flowchart LR
  RP["re-publisher<br/>edits content, keeps or<br/>mints Space secret"] --> ENV["successor envelope<br/>{K', kind: frozen, R',<br/>predecessor: (K,R)}<br/>sig by K'"]
  ENV -->|"bearer hand-over /<br/>pull catalog (#308)"| H["holder"]
  H --> V{"verify once, offline<br/>sig under K' · R' covers pages<br/>· optional evidence"}
  V -->|"envelope invalid"| X["reject artefact"]
  V -->|"envelope valid"| T{"local trust overlay<br/>does a peer I trust on (K,R)<br/>stand behind this claim?"}
  T -->|accept| NH["new holding of (K',R')<br/>+ local pred→succ link"]
  NH --> F{"old holding fate (§ 6 E)<br/>default: keep serving"}
  T -->|decline / ignore| NS["just a new Space<br/>claim = uninterpreted metadata"]
```

## 6. Options

**A. Declaration placement — pick (a).**

- (a) Inside the successor envelope, as an optional field covered by the `K'` signature. **Picked.** It survives bearer hand-over byte-identically — the claim travels with the artefact through every relay, which is exactly the path frozen Spaces spread by; it is self-verifying in the same pass as everything else; and "uninterpreted metadata" is literally true — a holder that does not care sees an opaque field in a valid envelope.
- (b) An artefact-adjacent standalone claim object, signed by `K'`. Kept as the fallback. It preserves envelope purity and avoids the association leak (§ 7) but is a second object that gets lost on precisely the bearer path that matters — a claim detached from its artefact is worth less than an envelope nobody reads.
- (c) A predecessor-side pointer or a lineage registry. **Rejected.** The predecessor's bytes are immutable — nothing can be written into them — and a registry is a protocol object the frozen design has no sequencer, no storage role and no writer for.

**B. Claim strength — pick (b) as optional.**

- (a) The bare `(K_pred, R_pred)` pair. The floor; costs a signature to mint.
- (b) The pair plus manifest-key-bound readership evidence. **Picked as optional hardening** — it bounds claims to the predecessor's readership without revealing anything to outsiders (only pred readers can verify it).
- (c) A predecessor-key co-signature. **Rejected** twice over: `K` may be destroyed at publication, so the strongest case cannot produce it; and a `K`-signed successor would be post-freeze authority — the same shape as the `K`-signed deny list the confidentiality-boundary section already rules out (GH-539 § 6).

**C. Secret lineage — guidance, not a pick.** Same-secret when the readership carries over (fix-up re-publications; the only path to ciphertext dedup); fresh-secret when the successor wants a different readership. Recommended client default: same-secret for re-publications that declare a predecessor.

**D. Acceptance policy — pick (a) with (b) as its pre-authorisation.**

- (a) Explicit per-claim accept. Always available; the floor.
- (b) A policy that pre-authorises claims delivered by peers the holder trusts _on the predecessor Space_ — a `can_sync_from` or manual grant naming `K_pred` (`specs/authorization.md:324`, `:348`). **Picked alongside (a).** Per-Space trust is the only trust object that exists today; predecessor-Space trust is its natural anchor because "a peer I already take this Space's bytes from" is exactly the trust the owner's scenario names.
- (c) Auto-follow chains — accept successors of accepted successors without asking. **Rejected as a default**: it drifts silently away from what the user accepted. A later opt-in is not foreclosed.

**E. Old-holding fate — pick (a) default, (b) offered.**

- (a) Keep serving the predecessor indefinitely. **Default** — holder sovereignty; a successor revokes nothing, and an old publication's availability is its holders', not its successor's.
- (b) Retire the predecessor after the successor is verified, gated by a sole-holder check — the coverage signal (GH-539 § 7) is the instrument that says whether this holder is the last serving holder of a piece. Offered as a deliberate action; never automatic.
- (c) Drop the predecessor on acceptance. Allowed as a storage decision — removal and reclamation already exist (`specs/space-identity.md:118`) — but never the default: it is how a swarm abandons a predecessor by accident.

## 7. Risks and gaps

| Risk / gap                                                                                  | Surface          | Bound the record gives it                                                                                                                                                                                                                                                                                          |
| ------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Lineage typosquatting — a `K'` that names a trusted `(K,R)` to inherit its standing         | local-trust      | Minting a claim costs a signature and nothing else; the claim inherits nothing — acceptance is the overlay's decision. Readership evidence bounds claims to insiders at most; an insider can still lie, so evidence is a spam bound, not a trust signal                                                            |
| Endorsement spoof — making a claim _look_ like the predecessor's endorsement                | local-trust, UI  | One direction is impossible: the predecessor's bytes cannot be edited to deny or endorse anything. The live risk is lexical — a client that renders "successor of `(K,R)`" as "`(K,R)` endorses this" manufactures endorsement from thin air. Bound rule: the claim is always phrased as authored by the successor |
| Rollback — re-presenting an older claim the holder already passed                           | local-trust      | The accepted-lineage record plus `issued_at` hints order what the holder has seen; accepting an older still-valid successor is a holding decision, never corruption — both publications keep verifying. There is no "current" to roll back                                                                         |
| Competing successors of one predecessor                                                     | protocol-visible | Two self-consistent claims about the same `(K,R)` — visible as a fork, displayed as a fork. Resolution is never protocol; it is social (which re-publisher the holder trusts) and can differ per holder without harming anyone                                                                                     |
| Claim spam — unsolicited claims cost the holder CPU and attention                           | local-trust      | Bounded by the delivery channel (catalog and peer trust) and the evidence check; the adjacent hole is already named in the spec — no inbound rate limit exists (`specs/authorization.md:230`)                                                                                                                      |
| Association leak — the declaration links `K'` to `(K,R)` for every observer of the artefact | protocol-visible | Inherent to the picked placement: the claim proves its author knew the predecessor. The adjacent-object option (§ 6 A-b) trades this away and loses bearer robustness. Worth the cost: the link is the mechanism's entire payload — hiding it is hiding the feature                                                |
| No canonical lineage / no protocol ordering                                                 | gap              | By design. "Which claim is the upgrade" is a per-holder fact; the protocol can only carry and authenticate claims                                                                                                                                                                                                  |
| Trust is per-Space, not per-peer                                                            | gap              | "Trusted re-publisher" resolves as a grant naming `K_pred` (`specs/authorization.md:324`, `:348`); a peer-wide trust primitive does not exist. A successor chain spanning Spaces the holder never shared has no anchor — such a claim is a claim about a stranger                                                  |
| Coverage membership does not transfer                                                       | gap              | The successor's receipt set is a new set under `K'`; a holder joins it fresh (or stays an uncounted bearer holder). Coverage of the predecessor does not follow the move — retiring predecessors drains their coverage honestly, which is what the sole-holder alert exists to show                                |
| Fetch-only holders see less                                                                 | gap              | No manifest diff, no evidence check — a pull-only holder can verify the envelope and nothing else. It accepts on delivery trust alone or not at all; the record does not pretend otherwise                                                                                                                         |

## 8. Recommendation

The picks, compactly:

- **Declaration**: an optional `predecessor: {space: K_pred, root: R_pred}` field inside the successor's envelope, covered by the `K'` signature; plus an optional manifest-key-bound readership-evidence tag.
- **Trust**: evaluated against the delivering peer and recorded locally; acceptance is explicit by default and may be pre-authorised by trust grants naming `K_pred`; auto-follow stays opt-in-later.
- **Move**: join-then-decide — the successor is an independent holding; the predecessor keeps being served until the holder chooses otherwise, with the sole-holder coverage check gating any retire suggestion.
- **Secret lineage**: re-publisher's choice; same-secret recommended for fix-up re-publications (it is the only configuration that dedups ciphertext).
- **Display**: the claim is always phrased as authored by the successor; readers get the manifest diff before they accept.

The six questions, answered:

1. **Both, and they are different things.** `(K_pred, R_pred)` identifies the predecessor; the `K'` signature binds the claim to the successor artefact (unforgeable as an attachment, trivially mintable as a claim); trust attaches to the delivering peer, never to a name inside the object. The declaration lives inside the successor envelope — artefact-adjacent is the fallback that loses the bearer path.
2. **Join-then-decide; yes, both.** Old and new holdings are independent objects, so the move is a local pointer flip with no network event and no availability window; holding both forever is legal and costs only storage.
3. **A valid new Space carrying an opaque field.** To a non-trusting holder the declaration is uninterpreted metadata; the only spoof that survives is lexical — a client mislabeling the claim as the predecessor's endorsement — which is why the display rule is part of the mechanism, not a nicety.
4. **Typosquatting and rollback stay local-trust** (claims are self-authenticating but never self-validating; ordering is a per-holder record); **competing successors are the one protocol-visible shape** — a fork the client shows rather than resolves. None of the three can corrupt a holding: every publication keeps verifying or failing on its own bytes.
5. **No invariant breaks.** The claim holds: "no successor can ever be valid" binds inside one `K` — enforced by the artefact itself, since a successor is a different `K'` and the equivocation residual already classes a second bundle under one `K` as a different Space. The receipt's `(K,R)` binding is untouched: receipts never transfer, the successor mints its own set under `K'`, and the predecessor's grants stay exactly as termless as before. `kind: frozen` on the successor asserts its _own_ immutability; a backward-looking pointer does not make it mutable.
6. **Dropping is permitted and usually safe, never automatic.** Accepting an upgrade permits dropping the old ciphertext through the ordinary removal path — the store already refcounts shared hashes (`specs/space-identity.md:118`), so under a same-secret successor every unchanged file's blob survives its predecessor's removal for free; under a fresh secret the two ciphertexts coexist fully and only reader-level dedup (download, materialised files) applies. The dedup door is therefore the storage hinge of this mechanism: the successor is the strongest case for secret reuse the design has.

The owner's remaining fork: accept this direction (the door graduates to a story when he wants it), defer it, or reject it — and, if accepted, whether the envelope fields ship with the first successor implementation or the claim starts adjacent and migrates in. On acceptance this record supersedes the GH-539 § 8 bullet, which is this door's one-paragraph form.

Nothing here makes a successor canonical: the mechanism standardises how a claim is carried and checked, and deliberately leaves "which claim is the upgrade" to the holder — the same place the frozen Space put everything else.
