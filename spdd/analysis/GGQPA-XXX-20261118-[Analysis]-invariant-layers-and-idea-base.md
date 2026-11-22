# [Analysis] Invariant layers and the idea base — documentation architecture

| Field | Value |
| --- | --- |
| ID | GGQPA-XXX-20261118 |
| Date | 2026-11-18 |
| Type | Documentation architecture proposal (docs only — no code, no `specs/` change, no new normative rules) |
| Status | Active — owner decisions recorded in review #527 |
| Stacked on | R8 (`GGQPA-XXX-202610300057`, PR #523) and `GGQPA-XXX-202611180050` (PR #525) |

## Status

- State: Active
- Readiness: the three questions in § 6 were answered in review #527; the base is split into `idea/protocol.md` and `idea/app.md`, and the idea layer stands.
- Source: owner brief of 2026-11-18 (this card).

## 1. Two layers, and the test that decides membership

**Idea layer** — a handful of owner-stated, stable, non-technical invariants and principles: the base the rest is built on. It answers "what must this product always be", not "how it does it".

**Detail layer** — derived, area-specific rules: R1–R14, M1a, M2/M3, P-CAP-01…35, the four replica questions of § 14.8, and today's enforced spec gates (`AUTH-*`, `DOC-KEY-*`, `TRUST-*`, …). Each carries the idea it serves and the assumption it rests on.

**Membership test — a statement enters the idea layer only when all four hold:**

1. **Owner-stated** — traceable to an owner quote or decision in the record, not to analysis inference.
2. **Non-technical** — no mechanism, wire field, key shape or code identifier.
3. **Stable** — still true if the stack, the crypto or the crate set changed tomorrow.
4. **General** — applies to the product or to a whole area, not to one flow.

Failing any clause puts the statement in the detail layer. A `derived` statement is promoted only on the owner's confirmation; until then it is marked `derived — needs owner confirmation`.

## 2. Provenance inventory

### 2.1 Owner-stated — idea-layer eligible

The base is split by what each statement can promise: `idea/protocol.md` holds structurally — a hostile fork cannot break it without breaking verification — while `idea/app.md` holds product facts and the `[client]` promises our software makes.

| # | What the owner stated | Where it comes from |
| --- | --- | --- |
| O1 | "**One-way (directional) trust.** The owner is the only source of grants and permissions. Permissions must NEVER propagate peer-to-peer. A grant is a local, owner-authored edge; revocation authority stays strictly on the granting side. The normative statements live in `specs/authorization.md` § "Directional Trust Model" (trust is directional, not bilateral) and the deny-by-default rules (AUTH-\*); see also the archived Story 18 and the GGQPA-018 directional-trust canvases under `spdd/prompt/`. NOTE: an older doc index points at `spec/design-principles.md` — that file does not exist in this repo; if the principles deserve their own normative doc, record that as a documentation gap in the analysis." | § 1.2 (brief), invariant 1 — the specs pointer and doc-gap NOTE are housekeeping for the analyst, not principle text; restated wording approved in R3 (§ 10.1). Owner review, #525: who may revoke holds structurally; what was already read is never taken back |
| O2 | "**Privacy first.** Deny-by-default everywhere; content and metadata always behind entitlements; minimal information leakage to unauthorized peers; no open discovery of content; fail-closed on errors." | § 1.2 (brief), invariant 2; owner review, #525: the discovery clause bars mandatory or default open discovery — an opt-in added later is allowed |
| O3 | "Continuous folder sync (Spaces) with invite-based sharing, read-only joins, revocable app-level write edges, event-sourced state (events → reducers → projections), and per-entitlement lifecycle (use count, expiry, revoke cascades)." | § 1.2 (brief), invariant 3; decomposed into six non-technical statements in `idea/read.md` § "What a member gets" — five restate O3/O6, the determinism sentence is derived (§ 2.2); "revocable app-level write edges" keeps its positive form in `idea/write.md` |
| O4 | P1 — "**Capability-based access control is the owner's stated preference.** Evaluate capability systems seriously (Meadowcap-style owned/communal capabilities with attenuation and one-way delegation, UCAN-style attenuable tokens, owner-signed cap chains) against the current Cedar + entitlement model and against ring/ACL models. Capabilities must be: owner-mintable, attenuable (delegate a strict subset), non-forgeable by holders, and revocable or lazily-revocable (expiry/epochs). A capability held by a peer MUST NOT become authority for that peer to mint onward authority beyond its own attenuation (one-way trust at the capability layer)." | § 1.3 (brief), P1 — the "evaluate" clause is a task for the analysis, not a principle; the preference has since become a decision (R3 confirmed the capability-native candidate, #523 ran the evaluation) and is stated as chosen; decomposed into three statements in `idea/read.md` § "What a member gets"; "delegate a strict subset" did not survive R8 (§ 14.3 removed `Mint`) — passing content on is sharing one's own Space |
| O5 | P2 — "**Sharing free disk space** (future): peers contribute spare storage to hold OTHER peers' content — a storage-pooling direction. Implies: storage providers hold OPAQUE content (ciphertext), can store and re-serve bytes with zero read ability, quotas/accounting of contributed space, and availability that survives the content owner going offline (note the link to merged Story 99 — this is its generalization)." Consequence 4: "Storage providers and backup/mirror peers are THIRD PARTIES in the trust sense: they must not be able to read, and must not be able to grant anything. Privacy-first means they learn minimal metadata (what does "minimal" cost in protocol design?)." | § 1.3 (brief), P2 + consequence 4; owner review, #525: "must not be able to grant" means no authority ever passes through the helper — re-serving the ciphertext it holds is unenforceable and accepted (a pull-only server stays pull-only; the recipient gains bytes, not keys); owner review, #527: storage pooling is a separate direction from the partial-holding / distributed-filehost door recorded in O17 — not another name for it |
| O6 | P3 — "**"Pull only" rights (backup / optional mirroring)** (future): a peer may FETCH content for backup — and optionally mirror it onward — but CANNOT read (decrypt) it. This splits today's single "Read" notion into at least: **Fetch** (pull ciphertext bytes), **Serve/Mirror** (re-offer those bytes to others), and **Read/Decrypt** (receive the key material). Backup and mirror peers hold ciphertext only; key release is the read capability and is decided by the owner side." | § 1.3 (brief), P3; owner review, #525: onward re-serving is out of protocol reach and accepted — the same "bytes, not keys" boundary as O5; owner review, #527: pull-only is an access level from day one, not a backup feature — multi-source fetching uses it even when read is held |
| O7a | A node that was not invited does not answer — no handshake, no refusal, no error; an uninvited probe meets silence | R2 review, § 9.2, tier T0; owner review, #527 split the original goal into a hard, testable statement and a soft one |
| O7b | Existence privacy is tiered, and its residue is named — the aim is to look like a dead port; traffic analysis, timing and relay/discovery metadata stay observable and are accepted | "Privacy first: hide the node's very existence from port scanning and timing probes" (R2 review, § 9.2 and § 6.5.12, tiers T1–T3); owner review, #525 makes it a promise about our software; owner review, #527 split it — § 9.2 records the honest limits |
| O8a | A re-share carries nothing of its origin — C's Space is B's own, with its own keys, history and membership; no wire artifact names A | "A shares with B (Read); B re-shares to C with any rights. C must see only B's share and nothing about A, unless C knows A through other trust" (R2 review, § 9.3; isolated-by-default re-confirmed in R5); owner review, #527 split it |
| O8b | The origin is not hidden from observation — who re-shared from whom can sometimes be inferred from timing and the order of possession, and that is accepted | R2 review, § 9.3 and the R5 note (the same residual as O15); owner review, #527 split it |
| O9a | Access has no expiry the user can see — a grant is not a countdown; it lasts as long as the owner's side keeps answering for it | R3 (§ 10.16), R4 (§ 11.2); owner review, #527 split it into the promise and the limit |
| O9b | Silence ends the grant, not the copy — when the owner's side stops answering, the holder stops using, serving and renewing the grant; the synced bytes stay, and freeing that storage is the client's own decision | R3 (§ 10.16), R4 (§ 11.2); scope is owned Spaces — a frozen grant carries no renewal at all (O17); owner review, #527 corrected the old "frees the storage" clause: an expired grant must not delete synced content. The detail layer said otherwise (R8 § 6.5.14, P-CAP-15) — that correction is delivered in the write round (this change) |
| O11a | Losing every device does not lose a Space — a recovery kit made once restores the owner's authority and the content, under the same identity; if the kit is gone too, nothing restores it and the Space must begin again | R4 (§ 11.5, § 6.5.15), R8 § 14.1 (per-owner kit), #525 § 8.3 (succession resumes under the same `K`); owner review, #527 split it |
| O11b | The master secret stays off anything that goes online — one offline copy by default, custodian pieces when the Space is meant to outlive the owner, and it comes out only for a deliberate ceremony | R4 (§ 11.5) — the record's "by default it lives on one offline medium", with split root and hardware key named as unplanned options; R6 § 12 (split kit); the inventory's old phrasing flattened the "by default" away |
| O12 | Co-ownership between people is not a requirement; the split kit is succession, not shared governance | R6, § 12; owner review, #527: co-ownership is not designed, but it is not forbidden either — the door stays open |
| O13 | "if there aren't good arguments there, I'd like Read to grant permission to serve, and at most the recipient decides whether it also wants to serve (always permitted by virtue of holding Read)." | R7, § 13 |
| O14 | One share is one Space — "the owner's model". **Open door, owner review #527:** a Space may hold more than the pick it was born from — the living spec records "1 Space = 1 filesystem root path" as "an intentional simplification" and says "the Space concept is designed to expand", and R8 never revisited that clause under `K`. Not decided; the write round must not forbid it. What is decided: one Space carries one head, one epoch key and one purge scope, so every Read holder sees everything the Space holds — content that must stay hidden from some holders is a separate Space | R8, § 14.2; `specs/space-identity.md` § "Space Is the Core Domain Unit" ("Current Simplification", 2026-05-04, never revisited); owner review, #527 |
| O15 | A Space's identity must not reveal its owner to chain holders — owner-softened: "should not be able to learn who owns it without effort — no wire artifact names the owner" | R8, § 14.1 (rejection of root = identity); owner review, #525 softened "must not learn" to "not without effort" — the accepted residuals are recorded in § 14.1 (the sequencer's certified device key is a public pseudonym; head-propagation timing can single out owner devices); owner review, #527: the sequencer pseudonym stays public — hiding it is not planned |
| O16 | kinhive builds its own protocol on iroh; other iroh-stack libraries only where they do not block these assumptions | owner decision, confirmed in review #527; the card's brief restated it. A direction statement: it names today's substrate on purpose, so the stability clause does not apply |
| O17 | Go with the frozen Space — "the torrent-like ones are to live forever by design" (translated); on the death question "succession only" — custodian kit release, no liveness-based handover. Partial holding / distributed filehost and proof of possession stay open doors — shelved, to remain implementable | owner review, #525 (2026-11-18); the decision record lives in the immortality analysis § 8.3 (`GGQPA-XXX-202611180050`, added by the #525 review commits) and card #539; the mechanics wait for #539 |
| O18 | kinhive is a polite peer — our node honours deny entries it has seen, respects other peers' rate limits and quotas, and backs off when the other side refuses; on the wire no duty to obey a limit exists, enforcement is the serving side's self-defence | owner review, #525 |
| O19 | One Space, one shared copy — writers see the same Space: a change made by one writer is part of what the other writers and every reader get; there are no private lanes per writer | Owner decision, 2026-11-19 (chat): "Jeden wspólny tor." — taken while walking the C-and-D scenario (one re-sharer, two downstream writers); answers the knowledge gap in `GGQPA-XXX-202610251130` § Knowledge Gaps |
| O20 | Nothing a writer sends is official until the owner's side puts it in order — one Space has one line of history, and only the owner's side fixes a change's place in it | Owner confirmation, 2026-11-19 (chat, walking the write-area statements): "Moja zasada — zostaw." — promoted from `derived` to owner-stated in the write round |
| O21 | A change either applies, merges without a decision, or comes back to its writer — changes that do not touch the same thing both apply; one that can be combined with what arrived first is combined by our software and resubmitted; anything that needs a choice returns to the writer | Owner decision, 2026-11-19 (chat): "Możesz od razu zapisać opcję B, ale też gdzieś dopisz, żeby przy implementacji zacząć od A a B zostawić na później." — replaces the recorded-conflict-copy statement; the A-then-B staging is recorded in R8 § 6.5.5 |
| O22 | A part of the Space, never the whole of it — what a writer may change is a bounded piece and the grant names its reach; the bound is on what a writer may change, not on what it may know | Owner decision, 2026-11-19 (chat, after the enforcement analysis): scope stays on Write. The test that removed scope from Read was enforceability — one epoch key opens everything — and the sequencer can enforce scope on write. The same day's later decision folded Delete into Write, so Delete has no granularity of its own |
| O23 | Inside its reach, writing is destructive — an overwrite can empty a file, there is no undo on the write path, and the protections are the bound itself and the recorded history, not a take-back | Owner confirmation, 2026-11-19 (chat): "To moje zdanie" — the sentence exists to cut the idea of a removal permission separate from write; the first half is a consequence of what write is, the second is the design's answer (no trash, no rollback) |
| O24 | Removing what exists is part of write, not a permission of its own | Owner decision, 2026-11-19 (chat): "Nie potrzebuję osobnego delete." — `Delete` folded into `Write`; the create-only caveat stays an open door in the capability format, reserved and outside v1 |
| O25 | A Space is born owned or frozen and keeps the shape it was born with — changing the shape means publishing the content as a new Space | Owner decision, 2026-11-19 (chat): the user picks torrent-style publication or a writable share; the kind is fixed at birth and both conversions are new Spaces. Frozen is first-class, not an owned Space's end state |

O10 is withdrawn from the owner-stated set on review (#527): "minimise stored state" is an engineering convention, not something a user can feel. It moves to § 2.2 as a detail-layer rule.

### 2.2 Derived — needs owner confirmation before promotion

Promotion waits for the round of the area a rule serves: the write round confirms the derived items that serve write, the backup round those that serve backup. Nothing is promoted in this change (owner review, #527).

| Group | Serves | Rests on |
| --- | --- | --- |
| R1–R14, M1a, M2, M3 (§ 14.6) | O1–O6 | ciphertext-only transport; the hash-is-capability property (§ 14.7) |
| P-CAP-01…35 (§ 5.4, § 12) | O1, O4 | holder-bound, offline-verifiable tokens; `K` as chain top |
| Replica questions (§ 14.8) | O5, O6 | the deferred replica concept; only the four questions exist |
| T0–T3 tiers (§ 6.5.12) | O7a, O7b | a knock-token mechanism; O7b states the goal, O7a the one guarantee, the tiers are analysis |
| Rights vocabulary, Mint removed (§ 5.5, § 14.3) | O4 | passing content on is sharing one's own Space; owner decision, 2026-11-19: there is no delegation of `Write` — a write grant is given by the owner to the peer it names and is never passed on |
| K1/K2, W1/b1/b2, dedup, quorum freshness, deny-list fetch gate | O1–O3, O9a, O9b | analysis-chosen mechanisms; several owner-accepted as defaults (A3, A7, A9, A10, A13) |
| Today's code gates (`specs/invariants.md`: `AUTH-*` etc.) | O1–O3 | the iroh-docs/gossip interim stack, already enforced and tested |
| Determinism — same history, same state (`idea/read.md` § "What a member gets") | O3 | the owner stated event sourcing; "holders that saw the same history arrive at the same result" is the analyst's reading of what it is for |
| Stored-state minimisation: dormant/closed are derived, not recorded (R4 § 11.3) | — housekeeping | an engineering convention, not a user-visible invariant; owner review #527 moved O10 here |

## 3. Proposed file layout and migration map

A new top-level directory **`idea/`** is justified because no existing tree fits: `specs/` is gated to current behaviour with test-bound IDs (R8 § 14.9 keeps R8 out of it for the same reason); `docs/` declares itself process-only; `spdd/analysis/` holds dated decision records. It also closes the gap R8 recorded in § 7.6 — `spec/design-principles.md` is referenced but does not exist. Owner review #527 split the base by what holds structurally and what is a product fact: `idea/protocol.md` and `idea/app.md` replace the single `principles.md`.

```mermaid
flowchart TD
  MAP["idea/README.md — map and membership test"]
  PROTO["idea/protocol.md — structural base"]
  APP["idea/app.md — product model, facts and client promises"]
  READ["idea/read.md — read area"]
  WRITE["idea/write.md — write area"]
  BACKUP["idea/backup.md — placeholder only"]
  MAP --> PROTO & APP
  PROTO --> READ & WRITE & BACKUP
  APP --> READ & WRITE & BACKUP
  subgraph Detail["detail layer (unchanged locations)"]
    R8["spdd/analysis/…iroh-stack-consolidation — R1–R14 · M1a · P-CAP · replicas"]
    SPEC["specs/ + specs/invariants.md — enforced gates"]
    WIRE["packages/protocol/WIRE.md — wire contract"]
  end
  Detail -.->|traces to| PROTO & APP
```

**Migration map — nothing physically moves.** The idea layer is additive; the detail layer stays where it is and gains traceability by reference only:

| Content | Stays at | Changes |
| --- | --- | --- |
| O1–O25 statements (O10 withdrawn) | quoted inside `idea/*` | new home — split between `protocol.md` and `app.md`; R8 keeps the verbatim record |
| R1–R14, M1a, P-CAP, MIR | R8 in `spdd/analysis/` | none — decision record |
| `AUTH-*` and the other enforced IDs | `specs/` + `specs/invariants.md` | none — generated index unchanged |
| Canvases, waivers, archive, review | `spdd/prompt/`, `spdd/review/`, `spdd/archive/` | none — history is not rewritten |
| Wire contract | `packages/protocol/WIRE.md` | none |

## 4. Roadmap in the owner's order

**(a) Read invariants first** — `idea/read.md` (drafted here). The app/protocol basics — what the app is, what a Space is, the three roles — open `idea/app.md`, since they serve every area; `read.md` uses that vocabulary and answers what a member gets and what must never happen on the read path. Deferred: how fetch authorisation, freshness and dedup work — those stay in R8.

**(b) Write invariants** — `idea/write.md`, **delivered in this change** (draft for owner review; nothing derived is promoted — that waits for the § 6 Q2 answer). It answers: who may change a Space, how a change becomes official (one sequencer), what revoking a writer means. It also owns the positive form of "revocable app-level write edges" (O3): the owner can let others write and take that back — the read area states only that write is a separate grant. And the `Mint` removal stands for write too: write is granted by the owner to the peer it names and is never passed on (§ 5.5, § 14.3). Write must also not harden the single-root assumption: a Space may later hold more than its first pick (O14), so the write design may not make growth impossible by accident. Deferred: conflicts, multi-writer, offline write — unsettled in R8 anyway (§ 14 scope, A12).

**(c) Backup-sharing invariants** — `idea/backup.md`, placeholder only. Must eventually answer: what a backup peer may hold and re-offer, how availability survives owner absence, and the honest limits (serving after lapse). Deferred: the replica questions MIR-1..4 and the coverage signal, open in § 14.8; the immortality analysis (#525) is this area's input — the owner picked the frozen Space there, leaving partial holding and proof of possession as open doors whose mechanics wait for #539. Storage pooling (P2) is a separate future area — contributed disk, quotas and accounting — not the same thing as partial holding.

## 5. Old-name sweep (deliverable 3)

Prose product mentions renamed `Kinhive` → `kinhive`/`Kinhive` in R8: **38 occurrences across 32 lines**. Kept verbatim, by reason:

| Kept text | Lines | Why |
| --- | --- | --- |
| `/kinhive/…` ALPN strings (incl. the proposed `/kinhive/space/1`) | 27, 235–237, 335–337, 406, 928, 938 | wire identifiers; the doc records the pre-#240 wire |
| `kinhive-protocol` | 924, 948, 971, 1800, 2006, 2079, 2361, 2598 | crate name (proposal) |
| `kinhive-net` | 610, 627 | facade crate name (proposal) |
| `Kinhive::Action::"Join"` | 1893 | code identifier verbatim (code now reads `Kinhive::Action`) |

`spdd/archive/` (6 files), `spdd/review/` (12 waivers) and older `spdd/` documents also carry the retired name; history is not rewritten — reported only. `specs/` keeps it solely in the `kinhive-review-2026-10` audit ID (2 sites), a historical review identifier.

## 6. Open questions (owner) — answered in review #527

1. **Home of the idea layer:** `idea/` in the repository root. `docs/idea/` and reviving `specs/design-principles.md` are dropped — `specs/` is gated to test-bound IDs that idea statements cannot have.
2. **Promotion:** per area and later. The write round confirms the derived items that serve write, the backup round those that serve backup; nothing is promoted in this change.
3. **Basics placement:** the model opens `idea/app.md`. `basics.md` is not created, and `read.md` stays area-scoped.
