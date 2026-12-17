# Analysis: Space immortality and owner loss — torrent-style availability vs owner-rooted authority

| Field      | Value                                                                               |
| ---------- | ----------------------------------------------------------------------------------- |
| ID         | GGQPA-XXX-202611180050                                                              |
| Date       | 2026-11-18                                                                          |
| Type       | Analysis                                                                            |
| Title      | Space immortality and owner loss — torrent-style availability vs owner-rooted Space |
| Status     | Active — owner picked the frozen Space; details deferred to #539                    |
| Stacked on | R8 (`GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`, PR #523)       |

## Status

- State: Active
- Readiness: Presented — the options in § 6 are non-normative proposals; none edits `specs/`, R8 or code. Owner review picked the frozen Space (§ 8.3); the details go to #539.
- Source: owner's question (translated, verbatim in § 1.1) + Story 99 (`#213`, `state:draft`).

## 1. Business Input

### 1.1 The owner's question (verbatim, translated)

> "The first inspiration for kinhive was the BitTorrent protocol. Torrents are immutable: when you share a set of files/directories you cannot later change their content without changing the torrent's identity (tell me if I'm wrong). Thanks to that, torrents are 'resistant' to the need to assign ownership to anyone: anyone who has the whole thing is a seed, anyone with part is a peer. In kinhive, however, a Space is someone's property, and so the loss of the owner means the loss of the only 'manager' of the Space. I want to analyse how/can one reconcile the torrent's 'stubborn immortality' (equality and expansion of the seed pool) with my plans for kinhive. I want the different possibilities (or the reason for their absence) and nicely visualised proposals."

### 1.2 What this analysis delivers

1. What BitTorrent actually guarantees — protocol fact separated from folklore, with BEP citations (§ 3).
2. Every operation that needs an owner key or owner role, in today's code and in R8, against five owner states (§ 4).
3. The structural thesis: three different "immortalities" are being conflated — byte availability, content verifiability, authority continuity (§ 5).
4. An options catalogue (A–H, § 6): mechanism, key custody, post-mortem survival, invariant impact, privacy, purge/revocation conflict, cost, diagram.
5. Conflict analysis and a verdict: which subset is achievable, which is structurally impossible, and why (§ 7).
6. A sequenced recommendation, open questions, and what was not verified (§ 8).

### 1.3 Method and conventions

Code citations are `file:line` in this worktree. BitTorrent claims cite BEP numbers. R8 claims cite its sections; R8 is a design document, not yet normative — where it contradicts today's code both are stated. "Must" claims carry a class: `[protocol]` holds structurally, even against a hostile fork — no head or deny entry signs without `K`, no ciphertext reads without its epoch key, possession is not authority; `[client]` is a promise about the node kinhive ships, not the wire — it honors deny entries it has seen, respects peers' limits, frees storage at lease end (AUTH-042: enforcement and courtesy are separate statements). "Owner" is a ROLE (must exist); "the owner" as a human or a machine is a NAME (need not persist). Nothing here proposes changing that.

## 2. Linked Work

| Item                                  | Relevance                                                                                                                                                                                                                                                                    |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R8 (PR #523, this branch)             | The owner-rooted plan this analysis stresses: § 5.3–5.4 concepts & P-CAP rules, § 6.5.15 owner devices, § 10.18 loss/destruction matrix, § 11.5 root & recovery kit, § 12 co-ownership rejection, § 14.1/14.6/14.7 identity, fetch rule, invariants, § 14.8 deferred replica |
| Story 99 — issue #213 (`state:draft`) | Provider persistence when the origin departs; "Chorrent" — every downloader becomes a seeder                                                                                                                                                                                 |
| Story 86 — issue #200                 | Purge end-to-end (Stories 86/91 settle purge consent with #213)                                                                                                                                                                                                              |
| Story 91 — issue #205                 | Peer-side policy for propagated destructive operations                                                                                                                                                                                                                       |
| Story 17 — issue #135                 | Backup Space model                                                                                                                                                                                                                                                           |
| Story 70 — issue #185                 | Three-peer swarm scenarios                                                                                                                                                                                                                                                   |
| Story 251 — issue #251                | Blob GC after purge                                                                                                                                                                                                                                                          |
| R6 (in R8 § 12)                       | Split kit already named a **succession tool**; co-ownership rejected as a requirement, gated before Phase 4                                                                                                                                                                  |
| P2/P3 (R8 § 6.7, § 14.8)              | E2EE plans and deferred replica work                                                                                                                                                                                                                                         |

## 3. What BitTorrent actually guarantees

### 3.1 Protocol facts

| Fact                                                                                                                                                                                                                                                                                                                                                    | BEP            |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------- |
| v1 infohash = SHA-1 over the **bencoded `info` dict** only — `piece length`, `pieces` (concatenated per-piece SHA-1), `name`, and `length`/`files`. The announce URL, announce-list, comment, created-by and `url-list` live in the metainfo file **outside** `info` — they are not covered by the infohash and can change without renaming the torrent | BEP 3          |
| v2: SHA-256 infohash; per-file Merkle trees over 16 KiB blocks; `piece layers` delivered by peers; hybrid torrents carry both formats and join **two swarms** under two infohashes                                                                                                                                                                      | BEP 52         |
| DHT is a Kademlia **rendezvous** — it maps infohash → peer addresses. It stores pointers, not bytes; it is not a persistence layer                                                                                                                                                                                                                      | BEP 5          |
| Mutable torrents exist: BEP 44 DHT mutable items (Ed25519 `k` + `salt` + `seq` + `sig`, ≤ ~1 KB) hold `{"ih": infohash}` — a signed, monotonically-versioned **pointer** whose content the holder's key alone can update. BEP 39 did the same over an HTTP feed                                                                                         | BEP 44, 46, 39 |
| Webseeds are transport accelerants outside the identity                                                                                                                                                                                                                                                                                                 | BEP 17, 19     |

### 3.2 Folklore corrections

- **"Immutable" is true but narrower than it reads.** The payload bytes, file names, lengths and piece geometry are committed by the infohash. Everything else about the torrent is mutable, and the ecosystem built a _designed_ mutable layer (BEP 46) on top: `pubkey+salt` names a moving target. The kinhive head chain is structurally BEP 46 — a signed pointer to an immutable snapshot — already, by design, not by accident.
- **"No owner" does not mean "resistant to ownership" — it means there is nothing to govern.** A torrent has no revocation, no deletion, no read ACL, no membership, no mutable state, no writes. Its "immortality" is largely the absence of an off-switch — precisely the functions R5 (purge), R4/M2 (revocation) and P-CAP-17 (sequencing) require kinhive to have. The owner is not overhead on a torrent design; it is the price of mutable, private, revocable sharing.
- **"The seed pool expands" is social, not protocol.** Seeding is voluntary; free-riding is normal; tit-for-tat chokes only while both sides are online and interested. Availability requires at least one live seeder or enough partial peers to cover the pieces — a torrent with zero interested parties is dead, and DHT gives it an obituary page (rendezvous for an empty set), not life support. BitTorrent's real trick is _aligning self-interest with availability_: people seed what they want to keep. Kinhive can copy that; it cannot copy the public advertisement that feeds it.
- **Anyone can mint the same torrent.** The infohash is self-certifying — there is no naming authority. In kinhive, `K` _is_ a naming authority (R8 § 14.1): only the root-derived chain can certify heads "for this Space". That is the incompatibility at the core of the question.

## 4. What the kinhive plan needs the owner for

### 4.1 Today's code — the owner node is the only mint, arbiter and sequencer

| Operation                                                                                                                | Evidence                                                                                                                     |
| ------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| Mint invites / tickets (always Read at transport; write is an app-level edge — `invite_service.rs:105`, comment 102–103) | `services/invite_service.rs:105` → `services/share_service/invites.rs:80`, `doc.share(share_mode,…)` at `invites.rs:129–138` |
| Serve entitlement claims to joiners (`/kinhive/entitlement-claim/1`)                                                     | `protocol/entitlement_claim.rs:49`, validation at 166–249                                                                    |
| Record peer grants; grants are projected per node                                                                        | `join_service.rs:541`; `trust_service.rs:72`                                                                                 |
| Gate blob fetches: a peer may fetch a hash only if the serving node has projected **that peer's** grant                  | `blob_auth.rs:332–364` (`DenyNoGrant` at 363)                                                                                |
| Author all writes (per-space `AuthorId`)                                                                                 | `fs/watcher.rs:215,233,303`; author per space in `space_authors` (`store/mirror_state/mod.rs:734`)                           |
| Revoke peers and disconnect them                                                                                         | `revocation_service.rs:273`, `auth.rs:137` (called at `revocation_service.rs:257`)                                           |
| Remove shares / purge (storage release, staged hash reclamation, optional purge)                                         | `share_service/lifecycle.rs:126–129`, purge semantics 244–266                                                                |
| Remember providers — **in-memory only**, rebuilt from grants+manifest, dropped on disconnect                             | `store/content_provider_registry.rs:19–20`, populated at `mirror_sync.rs:245–248`                                            |
| Re-register every local Space into the docs sync set at boot; 3 s sync loop                                              | `startup.rs:327,333`; `config.rs:119`                                                                                        |

Consequence already visible: a joiner node only projects **its own** grant, so it cannot authoritatively serve a third peer (`blob_auth.rs:354–358` checks the requester's grant). Provider hints are session-scoped. This is exactly the gap Story 99 names.

### 4.2 R8 — the owner role carries eight exclusive functions

| Function                                                                               | R8 basis                              |
| -------------------------------------------------------------------------------------- | ------------------------------------- |
| Mint & renew capabilities, finite windows                                              | P-CAP-01, -24/25                      |
| Sequence writes; sign heads under a term certificate (one sequencer at a time)         | P-CAP-17/18, § 14.1                   |
| Release epoch keys by owner-device standing (live-term holder always; standing window) | P-CAP-19, -30 as of R9; § 14.4 / § 15 |
| Revoke: deny-list entries sequenced into heads + epoch rotation                        | P-CAP-13, -28; § 14.7                 |
| Purge: crypto-shredding — destroys content keys, not derivability                      | P-CAP-23; R5                          |
| Emit liveness receipts that refresh holder acceptance leases                           | P-CAP-15                              |
| Certify devices, terms, key-release grants — root ceremonies (root offline)            | P-CAP-31/32                           |
| Recovery kit: seed + sealed key-service snapshot; split kit = succession tool          | P-CAP-33; § 11.5, § 12                |

### 4.3 Five owner states against those functions

| Function               | (a) offline                                                      | (b) one device lost                             | (c) all devices + offline medium lost          | (d) dead                        | (e) malicious                      |
| ---------------------- | ---------------------------------------------------------------- | ----------------------------------------------- | ---------------------------------------------- | ------------------------------- | ---------------------------------- |
| Grants / new joins     | paused; existing caps work to window end                         | same; lost cert is dormant authority (P-CAP-20) | dead                                           | dead                            | can mint for anyone                |
| Sequencing / heads     | frozen at last head; quorum reads still check freshness (§ 14.5) | same until re-certified                         | dead                                           | dead                            | equivocates, rewrites freshness    |
| Epoch-key release      | paused — no new readers                                          | same                                            | dead (keys live only in released copies + kit) | dead                            | hands keys to enemies              |
| Revocation / deny list | paused — M2 residue serves old ciphertext                        | same                                            | dead                                           | dead                            | revokes everyone                   |
| Purge                  | unavailable (or unverifiable)                                    | same                                            | impossible                                     | impossible                      | purges everything                  |
| Liveness receipts      | leases run out → holders may drop (P-CAP-15)                     | same                                            | leases expire globally                         | same                            | receipts keep leases alive         |
| Recovery / succession  | n/a                                                              | kit restores authority on a new device          | kit is the only path — if kit lost too, total  | kit/succession is the only path | kit in owner hands changes nothing |

Offline and dead are **indistinguishable to the network** (R8 § 6.5.14 calls this the honest cost). Any mechanism that reacts to "death" must first define it — that is the recurring hard sub-problem of options C/E/F.

```mermaid
flowchart LR
  subgraph Held["Held only by the owner role"]
    K["root / K / device keys"]
    KS["epoch keys + space secret"]
  end
  subgraph Dies["Dies with it"]
    D1["new grants & joins"]
    D2["new heads & writes"]
    D3["new epoch keys"]
    D4["revoke, purge, receipts"]
  end
  subgraph Lives["Lives without it"]
    L1["ciphertext on providers"]
    L2["last signed head - verifiable"]
    L3["keys already released"]
  end
  K --> D1 & D2 & D4
  KS --> D3
  L3 -.->|decrypts| L1
```

## 5. Concepts — three immortalities, one conflation

The question conflates three separable properties:

| #     | Immortality                                                       | Torrent mechanism                              | Kinhive status                                                                                                                          |
| ----- | ----------------------------------------------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| (i)   | **Byte availability** — ciphertext is fetchable                   | swarm + content addressing + voluntary seeding | partially built: `P-CAP-14` makes Serve follow Fetch; § 14.7 makes the hash the capability; Story 99 closes the discovery/retention gap |
| (ii)  | **Content identity / verifiability** — "this is the real content" | infohash over content                          | built-in: signed heads + manifest root + ciphertext hashes; any holder can verify a snapshot against `K` without the owner              |
| (iii) | **Authority continuity** — the Space keeps being _this_ Space     | **absent by design** — nothing needs it        | irreducibly owner-held: heads, keys, deny lists are signatures                                                                          |

(i) and (ii) are adoptable wholesale: the R8 fetch rule already says "anyone who can name a ciphertext hash may fetch it" — a swarm, minus the public rendezvous. (iii) cannot be adopted because BitTorrent never had it; you cannot inherit a property the donor lacks. Making (iii) ownerless does not remove the owner — it relocates ownership into whoever holds the successor/threshold/committee keys. The only honest choices are _who_ the owner is after the first owner (succession), _how many_ owners there are (co-ownership), or _whether the role lapses_ (mortality/archive).

Where the separation leaks:

- **Key release** couples (i) to (iii): ciphertext outlives the owner but decryption does not — no key-release device, no new readers, ever (K1, P-CAP-19). Bytes are immortal; readability is mortal.
- **Deny list freshness** couples (i) to (iii): providers serve what they can name; with no live sequencer the newest deny list freezes — M2's "former holder may serve old ciphertext" becomes permanent.
- **Leases and windows** are deliberate anti-immortality valves (P-CAP-15/24, Story 91): they free storage and expire access — and in doing so they bound (i) itself. Immortal bytes and owner-controlled retention are in direct tension.
- **The naming authority** is the deepest leak: a torrent swarm has no "this Space"; a Space swarm exists only under `K`. Whoever can certify under `K` _is_ the Space (§ 3.2 last row).

The layering this produces — an immutable, torrent-shaped content plane under a mutable, owner-signed pointer plane — is the hybrid named as Option H:

```mermaid
flowchart LR
  subgraph Mutable["Mutable pointer plane - dies with the signer"]
    direction TB
    HEAD["signed head {space, term, epoch, seq, root, prev, denied}"]
    HEAD --> NEXT["next head - needs a live sequencer"]
  end
  subgraph Immutable["Content plane - immortal like a torrent"]
    direction TB
    ROOT["manifest root - Merkle"]
    PAGES["encrypted pages"]
    BLOBS["ciphertext blobs - hash = capability"]
    ROOT --> PAGES --> BLOBS
  end
  HEAD -->|points at| ROOT
```

## 6. Options catalogue

All options are non-normative. "Survives death" is graded on three marks: **bytes** (i), **read** (readable by members), **works** (writes+grants+keys continue).

### Option A — ciphertext seed pool: Fetch-only holders + retention intent (P3 / Story #213)

Persist provider knowledge; holders declare "keep a full copy and serve it"; Fetch implies Serve (P-CAP-14); invites carry provider hints (requires consent — membership is sensitive). Closest to Story 99's own outline.

- **Keys:** unchanged; Fetch holders hold ciphertext only (R1).
- **Survives:** bytes — until acceptance leases/capability windows run out; read — to existing key holders; works — no.
- **Invariants:** R6 fetch-rule compatible; touches R7 (hints vs `N0` existence privacy — `startup.rs:146` today), R9 (quorum reads still work, § 14.5), M1a.
- **Privacy:** provider hints leak "peer X holds this Space" — needs per-holder consent, per Story 99.
- **Purge/revoke conflict:** retention intent vs Story 86 purge — the acceptance lease (P-CAP-15) is the valve that eventually frees storage after owner death; M2 lets a lapsed holder serve old ciphertext.
- **Cost/risk:** lowest — discovery + retention metadata; no cryptography changes.

```mermaid
flowchart LR
  M["members + Fetch holders"] -->|name hash| C["ciphertext"]
  C --> H["holder serves onward"]
  H --> M
```

### Option B — immutable signed snapshots, re-seedable by anyone; head as separate pointer

Formalize what is already true: `(head, encrypted pages, ciphertext blobs)` rooted at a signed manifest root is a self-verifying, content-addressed artifact — a torrent. Export "snapshot bundles"; any member can re-seed and any verifier can check against `K`. The signed head is the only mutable part (BEP 46 analog).

- **Keys:** head signed by term-certified device; verification needs `K` only.
- **Survives:** bytes + verifiability of every snapshot; read — key holders; works — no.
- **Invariants:** strengthens R8 (verify against manifest); M2 unchanged.
- **Privacy:** re-seeding by a member to outsiders leaks ciphertext (bandwidth only, § 14.7) — not plaintext.
- **Purge/revoke conflict:** snapshot immortality collides head-on with purge — R5 already concedes arithmetic derivability survives key destruction; bundles make the surviving residue _concrete and redistributable_. This is the sharpest conflict in the catalogue: purged content can persist as a verifiable snapshot.
- **Cost/risk:** small — packaging + a verify tool; the conflict is policy, not code.

```mermaid
flowchart LR
  H["signed head"] --> R["manifest root"]
  R --> P["pages"] --> B["blobs"]
  B -.->|re-seed, verify vs K| V["anyone"]
```

### Option C — succession: pre-signed succession certificate via the split kit

The split kit is already named a succession tool (R6/R8 § 12). Formalize: a root-signed **succession record** names the successor's key and activates at `term t+1`. Custodians (Shamir 2-of-3, SLIP-0039) reconstruct the seed and the sealed key-service snapshot and hand both to the successor; it re-derives `root_i`, certifies its own device under the same `K`, and resumes the head chain at `term t+1` — unbroken under `K`. Phase-4 already plans a _root-succession record_ for re-identification (§ 12) — the same primitive.

- **Keys:** the successor receives the reconstructed seed (hence `root_i`) and the sealed snapshot; custodians hold shares, never the whole; `K`, the Space's identity, does not change.
- **Survives:** everything — this is the only swarm-free path to (iii).
- **Invariants:** P-CAP-17 term fencing carries across the succession (term+1); P-CAP-31/32/33 reused.
- **Privacy:** successor inherits full visibility; custodians learn only that a kit exists.
- **Purge/revoke conflict:** none new — the successor _is_ the owner.
- **Cost/risk:** the dead-man problem: certificates that travel with devices were rejected in R4 for the same reason — activation must be gated by custodian reconstruction (offline) or a defined death condition (§ 7.1). Medium cost; unblocks replica and the Phase-4 gate. Note that this option is what R6's own trigger 11(a) names — "a second person must … rotate with no owner device online" — i.e. the reopening condition R6 pre-committed for exactly this question.

```mermaid
flowchart LR
  C1["custodians 2-of-3"] --> S["seed + snapshot"]
  S --> S2["successor certifies device"]
  S2 --> H["heads resume, term t+1"]
```

```mermaid
sequenceDiagram
  participant O as Owner device
  participant R as Offline root + kit
  participant C as Custodians (2-of-3)
  participant S as Successor
  participant P as Providers & members
  O->>R: ceremony: sign succession record (term t+1)
  Note over O,C: owner gone — devices lost or owner dead, network cannot tell which
  C->>C: reconstruct seed from shares (offline)
  C->>S: hand over seed + sealed key-service snapshot
  S->>S: re-derive root_i, certify own device, take term t+1
  S->>P: publish head under K — chain continues unbroken
  P->>P: verify term t+1 > t and K-chain, accept new sequencer
```

### Option D — co-ownership k-of-n (honest revisit)

Threshold root (FROST keeps Ed25519 verifiers unchanged — § 12) or k-of-n certified sequencers.

- **Keys:** the root split k-of-n — Shamir for cold recovery (exists) or FROST for live threshold signing (new work).
- **Survives:** everything, while ≥ k co-owners live and agree.
- **Invariants:** P-CAP-17 survives under threshold signing (one logical signer); breaks under committee sequencing (Invariant 1). Privacy: each co-owner sees all. Purge: now needs k signatures — trigger 11(a)'s edge.
- **Honest verdict:** R6's rejection stands, and its own trigger 11 shows why. Trigger 11(a) — a second person who must purge or rotate with no owner device online — is the succession question, answered by C. Trigger 11(b) — the Space outliving its holder — is already answered by the split kit. Only 11(c), "nobody may act alone", genuinely requires k-of-n, and it has not fired: recovery is a _who takes over_ problem, not a _who votes_ problem. What k-of-n would add beyond C is _online power-sharing_ — a threshold signature on root ceremonies (cheap via FROST, RFC 8032 verifiers unchanged) or committee sequencing (needs consensus — rejected in § 6.17; the § 14.5 quorum is readers sampling heads, not owners agreeing on state). Keep the Phase-4 gate; do not build committee sequencing.
- **Cost/risk:** highest; re-identification; real consensus risk if pushed into the write path.

```mermaid
flowchart LR
  R["k-of-n root"] --> Q["quorum signs"]
  Q --> H["heads"] --> B["bytes"]
```

### Option E — "dead Space" read-only archive: epoch keys escrowed or published at death

On a defined death condition, release the Space's epoch keys — to members (private archive) or openly (public archive). The Space freezes at its last head and becomes a readable artifact.

- **Keys:** released posthumously — which means **someone must hold them to release them**: a custodian, the kit, or an escrow agent. A purely protocol-level dead-release is impossible; E rides on C/F machinery.
- **Survives:** bytes + read (every released epoch); works — no.
- **Invariants:** R1 collapses by intent (Fetch-only members become readers); M2/R7 per variant.
- **Privacy:** member-release preserves the boundary; public release is irreversible and must be an explicit owner choice made **in life** — a will, not a default.
- **Purge conflict:** cannot coexist with a posthumous purge wish — releasing keys is the arithmetic R5 warns about.
- **Cost/risk:** medium; inherits the death-detection problem.

```mermaid
flowchart LR
  X["death condition met"] --> K["epoch keys released"]
  K --> A["frozen archive - readable"]
```

### Option F — social recovery / escrow / notary

Generalized C: custodians, a trusted person, or a notary service holds the sealed kit and releases it on a death proof, member vote, or time-lock. This is the _delivery mechanism_ for C and E — the kit's Shamir split already exists (§ 11.5).

- **Keys:** custodians hold shares (Shamir split kit, § 11.5); no custodian alone holds the whole.
- **Survives:** whatever the released material unlocks (C: authority; E: readability).
- **Invariants/privacy/purge:** inherits the variant it serves (C or E); adds no new invariant pressure but adds a social trust assumption the protocol cannot verify — coercion surface, dead-custodian churn.
- **Cost/risk:** operational, not cryptographic — custodian management.

```mermaid
flowchart LR
  O["owner"] -->|sealed kit| N["custodians/notary"]
  N -->|proof of death / vote / timelock| S["successor or members"]
```

### Option G — accept mortality (the honest default)

Authority dies with the owner; ciphertext availability survives on providers per leases and Store contracts; members keep what they already decrypted. This is today's implicit design — every other option is an improvement on it, and it should be _named and documented_ rather than discovered.

- **Keys:** unchanged; they die with their holder.
- **Survives:** bytes + read-held; works — no.
- **Invariants:** none touched — this is the baseline the invariants already imply. Privacy: unchanged. Purge conflict: none; cost: zero.

```mermaid
flowchart LR
  D["owner key dead"] --> F["frozen head"]
  F --> C["providers serve ciphertext"]
  C --> M["members read what they hold"]
```

### Option H — hybrid: owner-signed mutable head over torrent-like immutable segments

This is not a new option — it is the correct _name_ for the R8 design: BEP 46 head + BEP 3/52 content layer. Value of naming it: the torrent half (B's snapshot bundles, A's swarm) is adoptable now; the mutable half (iii) needs succession (C) or mortality (G). See § 5 diagram.

### Dropped as vacuous

- **Public swarm / DHT rendezvous** — contradicts R7, M1a and existence privacy (§ 6.5.12) wholesale; that is a different product, not an option for kinhive.
- **Ownerless writes via CRDT** — survives only as the deferred b2 path (trigger 3); it does not solve key release, revocation or membership — a CRDT Space is communal ownership under another name.

## 7. Conflicts, verdict and risks

### 7.1 The conflict table

| Tension                                      | Resolution sketch                                                                                                                                                                                                                                               |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Immortality vs purge (R5)                    | Purge destroys the stored path and the keys, never the arithmetic — snapshots (B) and key escrow (E) both make the residue explicit. Choose per Space: _ephemeral_ (no bundles, no escrow) vs _archival_ (bundles + succession). One flag, two honest products. |
| Revocation vs re-seeding (M2)                | A lapsed holder may serve ciphertext it holds — immortality amplifies this into permanence once the deny list freezes. Mitigation stays R4's: epoch rotation protects the future; deny lists protect the present while a sequencer lives.                       |
| Privacy default vs public swarm (R7, M1a)    | Swarm yes, _public_ rendezvous never. Discovery stays capability-gated (provider hints inside invites, not DHT).                                                                                                                                                |
| Equality vs access control (R1/R6)           | "Everyone is a seed" maps to Fetch-only holders — equal at the ciphertext layer, deliberately unequal at the key layer. That asymmetry is the design, not a defect.                                                                                             |
| Ownerless writes vs one sequencer (P-CAP-17) | Impossible without a successor: a head is a signature, and a dead key signs nothing. No swarm fixes this.                                                                                                                                                       |
| Storage cost & free-riding (A5)              | Kinhive has no tit-for-tat; retention is voluntary, bounded by leases/quotas — same economic reality as torrents, minus public advertising. Measure Story 99 before assuming the pool forms.                                                                    |
| Consent for destructive ops (Stories 86/91)  | The same acceptance-lease machinery that bounds immortality is where purge consent lands — solve once, in #200/#205.                                                                                                                                            |
| **The dead-man problem**                     | Offline vs dead is unobservable. Every option C/E/F variant needs a death definition chosen by the owner _in life_: explicit custodian release is the only safe default — liveness-based auto-handover will eventually fire on a long offline.                  |

### 7.2 Verdict

| Claim                                                 | Achievable?                                                                                                                                                                                                                                                                          |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Bytes stay fetchable**                              | Yes — A + B + the existing Serve-follows-Fetch rule; bounded by the retention valves the owner chose in life.                                                                                                                                                                        |
| **Space stays readable**                              | Yes for existing key holders, automatically; for new readers after death, only via key escrow (E/F) — someone must hold keys to release them.                                                                                                                                        |
| **Space keeps working** (writes, grants, key release) | **Impossible without a successor.** Structurally, not economically: every continuation function is a signature from a dead key. Any mechanism that lets another party sign _is_ succession (C/D/F). Consensus does not remove the owner — it makes the committee the owner (§ 6.17). |
| **All three together, ownerless**                     | Structurally impossible: it requires a mutable authority that no key controls — a signature with no signer.                                                                                                                                                                          |

```mermaid
flowchart LR
  subgraph P1["A + B: swarm and snapshots"]
    direction TB
    S1["signer: dead K"] --> H1["head: frozen"]
    H1 --> B1["bytes: re-seeded, verifiable"]
    B1 --> W1["read-held; no writes"]
  end
  subgraph P2["C + F: succession"]
    direction TB
    S2["signer: successor K'"] --> H2["head: resumes"]
    H2 --> B2["bytes: continuous"]
    B2 --> W2["works fully"]
  end
  subgraph P3["D: k-of-n root"]
    direction TB
    S3["signer: k of n"] --> H3["head: quorum-signed"]
    H3 --> B3["bytes: continuous"]
    B3 --> W3["works while k live"]
  end
  subgraph P4["G + E: mortality / archive"]
    direction TB
    S4["signer: none"] --> H4["head: frozen"]
    H4 --> B4["bytes: provider-held"]
    B4 --> W4["archive read only"]
  end
  P1 ~~~ P2 ~~~ P3 ~~~ P4
```

## 8. Recommendation

Three moves, cheapest first:

1. **Ship the torrent half that is already designed — Option A** (Story #213): persist provider knowledge, retention intent, provider hints in invites with holder consent. Prototype and _measure_: does a seed pool actually form without public advertising? Unblocks Story 99, P3 groundwork, and the quorum-head read path (§ 14.5).
2. **Name and package the hybrid — Option B inside H**: define the snapshot-bundle format (head + pages + blobs, verifiable against `K`) as an export/import artifact. Cheap, no protocol change, and it turns every complete member into a redundant archive — the foundation a deferred replica (§ 14.8) will reuse.
3. **Design succession before Phase 4 — Option C delivered by F**: the split kit exists; what is missing is the succession-record format, the term+1 activation rule, and the death-condition UX. Phase 4 already re-identifies every Space and plans a root-succession record — this is the one cheap moment to add it. Unblocks the § 12 co-ownership gate (the honest answer to k-of-n is "succession covers the case").

Explicitly **not**: public rendezvous/DHT; committee sequencing; liveness-based automatic handover; publishing epoch keys by default; reopening k-of-n as a requirement.

### 8.1 Open questions for the owner

1. **What should a Space be after you are gone — ephemeral, archival, or inheritable?** — **resolved in review: the frozen Space (§ 8.3)**. Options: per-Space flag (`ephemeral` = no bundles/escrow; `archival` = member key escrow + frozen archive; `inheritable` = succession record). Recommendation: support all three, default `ephemeral` — it preserves purge semantics and keeps the current design honest; the others are opt-in.
2. **Who may define your death — and is automatic liveness-based handover acceptable?** Options: custodian-only release (recommended — safe, human, matches the kit) vs N-days-offline auto-activation (dangerous: offline ≠ dead; if chosen, require a long window + holder-visible activation). Recommendation: custodian release for succession; never auto-activate _authority_ — auto-release of _read keys_ (archive mode) is defensible. **Resolved in review: succession only (§ 8.3).**
3. **Retention after presumed death:** should acceptance leases keep freeing storage when the owner can never renew receipts? Options: keep the lease (storage hygiene wins, bytes die eventually — recommended; immortality-by-accident is not a policy) vs owner-configured "indefinite retention" per Space (pairs with `archival`) — **resolved in review: a termless standing receipt for frozen Spaces (§ 8.3); owned Spaces keep the lease.**

### 8.2 What I did not verify

- BEP 44 item limits/`seq` semantics cited from BEP 46 + secondary sources, not re-verified against the BEP 44 text.
- FROST operational cost for k-of-n ceremonies; SLIP-0039 share-count limits — design-level only.
- No runtime experiments: seed-pool formation, quorum freshness under a frozen head, and lease-expiry drop rates are unmeasured.
- Story 99's issue #213 state was `draft` at fetch time; Stories 86/91 (#200/#205) referenced by title, bodies not re-read.
- R8 § 14.4's keyed-convergent derivation (ciphertext hash membership-binding) taken as designed; interplay with publicly re-seeded bundles (does hash-naming leak membership to outsiders who guess hashes?) not analysed.
- This document proposes nothing normative; R8, `specs/` and code are untouched.

### 8.3 Owner decision (review, #525)

The owner answered the open questions on 2026-11-18:

- **Direction: the frozen Space** ("Idźmy w zamrożony Space"). A Space is published once, its keys are given to a fixed set of holders, and the owner may then disappear; after the freeze no authoritative function is needed and every holder is an equal seed of the ciphertext. The costs are the ones the catalogue already names: no revocation after the freeze, no membership control once a key is out, purge impossible by construction. The mechanics and invariants go to **#539**, which depends on this PR — the base principles and base invariants come first, the frozen-Space details later.
- **Partial holding stays an open door.** A collection no single node holds in full — a frozen Space initialised by a peer that holds everything, then served by peers selectively syncing chunks — is not built now, but nothing here may foreclose it.
- **Proof of possession stays on the shelf**, as a further extension: a peer may eventually have to prove it holds the fragments it declares. Keep it implementable; do not design it here.

- **Q2 — succession only.** Authority moves only through succession: a custodian releases the split kit, the successor re-derives `root_i`, certifies its own device under the same `K` and resumes heads at `term t+1`. Liveness-based handover is not designed: a network cannot tell offline from dead, so an inactivity timer eventually fires on a long offline. Automatic release of _read_ keys in an archival Space remains defensible; automatic transfer of _authority_ does not.
- **Q3 — frozen grants never expire.** A frozen Space is published as a new Space: the content is republished under a new secret and each holder in the fixed set receives a termless receipt, verifiable offline against `K`; after the freeze there are no liveness receipts and no lease left to refresh, so the acceptance lease (P-CAP-15) stops applying to that Space. The scope is frozen Spaces only: an owned Space without a successor still dies on its leases — its availability is the owner's policy, a frozen Space's availability is a structural constant. The honest boundary of "forever": the protocol guarantees no expiry and no off switch — exactly what a torrent gives — not physical persistence; a holder may abandon the Space at will and the receipt binds honest clients, not a stranger's disk. Coverage per piece plus the sole-holder alert therefore stay in #539: they turn "lives forever" into something measurable rather than a promise.
- **Two modes, not three.** The `ephemeral` flag from § 8.1 Q1 collapses into "do not freeze": a Space is either owned (lease-governed, may die) or frozen (termless, torrent-shaped), and the flag no longer needs to exist.
- **What #539 inherits.** The renewal machinery disappears — renew-by-any-holder, horizons, post-freeze grace. What remains is the termless receipt format, the holder's informed consent at accept time (it knows the grant will not expire and sets its own quota), and the coverage signal. The cost named for the frozen Space stands: no revocation after the freeze, no membership control once a key is out, no purge by construction.
