# [Analysis] Invariant layers and the idea base — documentation architecture

| Field      | Value                                                                                                            |
| ---------- | ---------------------------------------------------------------------------------------------------------------- |
| ID         | GGQPA-XXX-20261118                                                                                               |
| Date       | 2026-11-18                                                                                                       |
| Type       | Documentation architecture proposal (docs only — no code, no `specs/` change, no new normative rules)            |
| Status     | Active — presents for owner review                                                                               |
| Stacked on | R8 (`GGQPA-XXX-202610300057`, PR #523) and `GGQPA-XXX-202611180050` (PR #525)                              |

## Status

- State: Active
- Readiness: the three open questions in § 6 need the owner's pick before `idea/` leaves draft.
- Source: owner brief of 2026-11-18 (this card).

## 1. Two layers, and the test that decides membership

**Idea layer** — a handful of owner-stated, stable, non-technical invariants and principles: the base the rest is built on. It answers "what must this product always be", not "how it does it".

**Detail layer** — derived, area-specific rules: R1–R14, M1a, M2/M3, P-CAP-01…35, MIR-1..4, and today's enforced spec gates (`AUTH-*`, `DOC-KEY-*`, `TRUST-*`, …). Each carries the idea it serves and the assumption it rests on.

**Membership test — a statement enters the idea layer only when all four hold:**

1. **Owner-stated** — traceable to an owner quote or decision in the record, not to analysis inference.
2. **Non-technical** — no mechanism, wire field, key shape or code identifier.
3. **Stable** — still true if the stack, the crypto or the crate set changed tomorrow.
4. **General** — applies to the product or to a whole area, not to one flow.

Failing any clause puts the statement in the detail layer. A `derived` statement is promoted only on the owner's confirmation; until then it is marked `derived — needs owner confirmation`.

## 2. Provenance inventory

### 2.1 Owner-stated — idea-layer eligible

| #   | What the owner stated                                                                                                                     | Where it comes from                                                        |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| O1  | "One-way (directional) trust. The owner is the only source of grants and permissions. Permissions must NEVER propagate peer-to-peer…"      | § 1.2 (brief); restated wording approved in R3 (§ 10.1)                    |
| O2  | "Privacy first. Deny-by-default everywhere; … no open discovery of content; fail-closed on errors."                                        | § 1.2 (brief)                                                              |
| O3  | "Continuous folder sync (Spaces) with invite-based sharing, read-only joins, revocable app-level write edges, event-sourced state…"        | § 1.2 (brief)                                                              |
| O4  | P1 — capability-based access is the stated preference: owner-mintable, attenuable, non-forgeable, revocable; a held cap never mints onward | § 1.3 (brief)                                                              |
| O5  | P2 — peers contribute spare storage holding OPAQUE ciphertext; "must not be able to read, and must not be able to grant anything"          | § 1.3 + brief consequence 4                                                |
| O6  | P3 — a peer may FETCH for backup and mirror onward, but CANNOT read                                                                        | § 1.3 (brief)                                                              |
| O7  | "Hide the node's very existence from port scanning and timing probes"                                                                      | R2 review, § 9.2                                                           |
| O8  | Re-share hides the origin: "C must see only B's share and nothing about A" — isolated-by-default                                           | R2 review, § 9.3; re-confirmed in R5                                       |
| O9  | Grants read as "no expiry" to the user but refresh underneath; when the owner's side stops answering, the holder drops the grant and frees storage | R3 (§ 10.16), R4 (§ 11.2)                                     |
| O10 | Minimise stored state: dormant/closed are derived, not recorded                                                                            | R4, § 11.3                                                                 |
| O11 | The root lives on one offline medium; the recovery kit restores authority and content                                                 | R4 (§ 11.5)                                                           |
| O12 | Co-ownership between people is not a requirement; the split kit is succession, not shared governance                                       | R6, § 12                                                                   |
| O13 | "I'd like Read to grant permission to serve, and at most the recipient decides whether it also wants to serve"                            | R7, § 13                                                                   |
| O14 | One share is one Space — "the owner's model"                                                                                               | R8, § 14.2                                                                 |
| O15 | A Space's identity must not reveal its owner to chain holders                                                                              | R8, § 14.1 (rejection of root = identity)                                  |
| O16 | kinhive builds its own protocol on iroh; other iroh-stack libraries only where they do not block these assumptions                         | this card's brief                                                          |

### 2.2 Derived — needs owner confirmation before promotion

| Group                          | Serves   | Rests on                                                                                       |
| ------------------------------ | -------- | ---------------------------------------------------------------------------------------------- |
| R1–R14, M1a, M2, M3 (§ 14.6)   | O1–O6    | ciphertext-only transport; the hash-is-capability property (§ 14.7)                            |
| P-CAP-01…35 (§ 5.4, § 12)      | O1, O4   | holder-bound, offline-verifiable tokens; `K` as chain top                               |
| MIR-1..4 (§ 14.8)              | O5, O6   | the deferred replica concept; only the four questions exist                  |
| T0–T3 tiers (§ 6.5.12)         | O7       | a knock-token mechanism; O7 states the goal, the tiers are analysis                            |
| Rights vocabulary, Mint removed (§ 5.5, § 14.3) | O4       | passing content on is sharing one's own Space                                                  |
| K1/K2, W1/b1/b2, dedup, quorum freshness, deny-list fetch gate | O1–O3, O9 | analysis-chosen mechanisms; several owner-accepted as defaults (A3, A7, A9, A10, A13) |
| Today's code gates (`specs/invariants.md`: `AUTH-*` etc.) | O1–O3 | the iroh-docs/gossip interim stack, already enforced and tested                                |

## 3. Proposed file layout and migration map

A new top-level directory **`idea/`** is justified because no existing tree fits: `specs/` is gated to current behaviour with test-bound IDs (R8 § 14.9 keeps R8 out of it for the same reason); `docs/` declares itself process-only; `spdd/analysis/` holds dated decision records. It also closes the gap R8 recorded in § 7.6 — `spec/design-principles.md` is referenced but does not exist.

```mermaid
flowchart TD
  MAP["idea/README.md — map and membership test"]
  BASE["idea/principles.md — owner-stated base (O1–O16)"]
  READ["idea/read.md — read area"]
  WRITE["idea/write.md — placeholder only"]
  BACKUP["idea/backup.md — placeholder only"]
  MAP --> BASE --> READ & WRITE & BACKUP
  subgraph Detail["detail layer (unchanged locations)"]
    R8["spdd/analysis/…iroh-stack-consolidation — R1–R14 · M1a · P-CAP · MIR"]
    SPEC["specs/ + specs/invariants.md — enforced gates"]
    WIRE["packages/protocol/WIRE.md — wire contract"]
  end
  READ -.->|traces to| Detail
```

**Migration map — nothing physically moves.** The idea layer is additive; the detail layer stays where it is and gains traceability by reference only:

| Content                                 | Stays at                                  | Changes                                                        |
| --------------------------------------- | ----------------------------------------- | -------------------------------------------------------------- |
| O1–O16 statements                       | quoted inside `idea/*`                     | new home; R8 keeps the verbatim record                          |
| R1–R14, M1a, P-CAP, MIR                 | R8 in `spdd/analysis/`                    | none — decision record                                          |
| `AUTH-*` and the other enforced IDs     | `specs/` + `specs/invariants.md`          | none — generated index unchanged                                |
| Canvases, waivers, archive, review      | `spdd/prompt/`, `spdd/review/`, `spdd/archive/` | none — history is not rewritten                             |
| Wire contract                           | `packages/protocol/WIRE.md`               | none                                                            |

## 4. Roadmap in the owner's order

**(a) Read invariants first** — `idea/read.md` (drafted here). It carries the app/protocol basics inside it, since the basics are what make the roles legible. Must answer: what the app is, what a Space is, the three roles, and what must never happen on the read path. Deferred: how fetch authorisation, freshness and dedup work — those stay in R8.

**(b) Write invariants** — `idea/write.md`, placeholder only. Must eventually answer: who may change a Space, how a change becomes official (one sequencer), what revoking a writer means. Deferred: conflicts, multi-writer, offline write — unsettled in R8 anyway (§ 14 scope, A12).

**(c) Backup-sharing invariants** — `idea/backup.md`, placeholder only. Must eventually answer: what a backup peer may hold and re-offer, how availability survives owner absence, and the honest limits (serving after lapse). Deferred: the replica questions MIR-1..4 and the coverage signal, open in § 14.8; the immortality analysis (#525) is this area's input.

## 5. Old-name sweep (deliverable 3)

Prose product mentions renamed `Kinhive` → `kinhive`/`Kinhive` in R8: **38 occurrences across 32 lines**. Kept verbatim, by reason:

| Kept text                                                              | Lines                                   | Why                                                              |
| ---------------------------------------------------------------------- | --------------------------------------- | ---------------------------------------------------------------- |
| `/kinhive/…` ALPN strings (incl. the proposed `/kinhive/space/1`) | 27, 235–237, 335–337, 406, 928, 938     | wire identifiers; the doc records the pre-#240 wire              |
| `kinhive-protocol`                                                  | 924, 948, 971, 1800, 2006, 2079, 2361, 2598 | crate name (proposal)                                        |
| `kinhive-net`                                                       | 610, 627                                | facade crate name (proposal)                                     |
| `Kinhive::Action::"Join"`                                           | 1893                                    | code identifier verbatim (code now reads `Kinhive::Action`)      |

`spdd/archive/` (6 files), `spdd/review/` (12 waivers) and older `spdd/` documents also carry the retired name; history is not rewritten — reported only. `specs/` keeps it solely in the `kinhive-review-2026-10` audit ID (2 sites), a historical review identifier.

## 6. Open questions (owner)

1. **Home of the idea layer:** new `idea/` (proposed), `docs/idea/`, or reviving `specs/design-principles.md`? `specs/` is not recommended — its gates require test-bound IDs that idea statements cannot have.
2. **Promotion:** confirm any derived items as hers now, or leave all derived until the write/backup rounds? Recommended: the latter; promote per-area later.
3. **Basics placement:** app/protocol basics inside `idea/read.md` (proposed) or a separate `idea/basics.md`?
