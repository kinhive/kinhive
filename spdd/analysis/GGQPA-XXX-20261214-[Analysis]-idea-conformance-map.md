# Idea-layer conformance map — the critical path to implementation

## Status

- State: Analysis complete — a read-only conformance pass over `idea/*.md` against `origin/main`. It proposes no edit to `idea/`; that layer is owner-stated.
- Tree: `origin/main` @ `1bdecfc0` (merge of #645), read on 2026-12-14. Every anchor was taken from `git show origin/main:<path>` or `git grep` on that tree, never from the shared checkout.
- Readiness: reported to the owner. Each increment in § 10 is gated by its own Canvas; nothing here is a Canvas.

## 1. Why this exists

The owner's question is "what is the critical path to an app that actually behaves as `idea/` says". The idea layer was written to be true of a product that does not exist yet: it describes held permissions, a pull-only access level, a frozen shape, an owner-ordered history and a recovery kit. Today's binary is a folder mirroring product over `iroh-docs`. A merged docs round leaves no conformance map, so this file is it: one row per idea statement, the tree anchor that satisfies or contradicts it, and the increment that closes the gap.

The map is deliberately blunt. A statement is `ALIGNED` only when something in the tree enforces it _and_ a bound test or spec pins it; prose in `spdd/analysis/` is design, not enforcement, and is never cited as an anchor for a shipped verdict.

## 2. Verdicts

| Verdict           | Meaning                                                                                               |
| ----------------- | ----------------------------------------------------------------------------------------------------- |
| `ALIGNED`         | Shipped mechanism plus a bound test or spec ID enforces the statement on `origin/main`.               |
| `GAP ⟨partial⟩`   | Something ships and covers part of the statement; the anchor names what ships and what is missing.    |
| `GAP`             | Nothing in the tree makes the statement true, or the tree contradicts it.                             |
| `UNPROVEN`        | The mechanism may exist but nothing in the tree pins the statement; no test would fail if it broke.   |
| `NOT-EXPRESSIBLE` | The statement's subject does not exist in the product yet, so no mechanism can satisfy or violate it. |

An `Issue` cell of `none` means no card covers the gap — that is a finding, not a formatting choice.

## 3. The headline

Three claims carry most of the distance, and they are the ones a reader will not expect:

1. **The product has no pull-only peer.** `Right::Fetch` exists as wire vocabulary (`packages/protocol/src/rights.rs:17`) and the backend still models a capability as two-valued Read/Write (`packages/protocol/src/id.rs:80-85`). Everything `idea/backup.md` promises about a holder that cannot read is therefore unexpressible today, not merely unimplemented.
2. **A Space's identity is the owner's key.** `SpaceId` is a 32-byte id (`packages/protocol/src/id.rs:14`) that the plan decouples from the root only in the planned protocol (R8 § 14, identity `seed → root → K`). `idea/protocol.md` states a Space's identity does not name its owner; today it does.
3. **Two spec MUSTs are recorded as not met on the wire.** `AUTH-031` and `TRUST-006` both carry `**Not met:**` in `specs/authorization.md` (`:102`, `:353`). `idea/app.md`'s "deny-by-default" and `idea/read.md`'s "a stranger learns that a Space — or the node — exists" inherit that residue directly.

## 4. `idea/app.md`

| #   | Statement (≤10 words)                                 | Verdict         | Anchor                                                                                                                                                                                              | Issue      |
| --- | ----------------------------------------------------- | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| A1  | A re-publication may inherit the old one's readership | `GAP`           | No frozen publication exists; only the receipt verifier ships (`packages/backend/src/protocol/coverage.rs:5` — "Rung 3b holds no frozen publication")                                               | #571, #603 |
| A2  | Continuous folder sync, shared as Spaces              | `ALIGNED`       | Watcher plus reconciler plus mirror sync (`packages/backend/src/services/share_service/mirror_sync.rs`, `packages/backend/src/reconciler/`)                                                         | none       |
| A3  | Co-ownership is not designed, and not forbidden       | `ALIGNED`       | One owner per Space; grants are owner-authored (`packages/backend/src/domain/grant_reducer.rs:3`)                                                                                                   | none       |
| A4  | Losing every device does not lose an owned Space      | `GAP`           | The recovery kit is a design row only (`specs/invariants.md:340`, P-CAP-33); `git grep -iE 'recovery kit\|succession' -- packages/` is empty                                                        | none       |
| A5  | The master secret stays off anything that goes online | `GAP`           | No master-secret or kit object exists in the tree; nothing holds it, so nothing keeps it offline                                                                                                    | none       |
| A6  | Privacy first — deny-by-default, fail-closed          | `GAP ⟨partial⟩` | Fail-closed holds in blob auth; deny-by-default does not: `AUTH-031` and `TRUST-006` carry `**Not met:**` (`specs/authorization.md:102`, `:353`) with three named channels                          | none       |
| A7  | A node that was not invited does not answer           | `GAP`           | The endpoint is built with `presets::N0` (`packages/backend/src/startup.rs:146`) and no `incoming_filter` is installed; auth runs after the handshake (`packages/backend/src/auth.rs:49`)           | none       |
| A8  | Existence privacy is tiered, its residue named        | `GAP`           | Tier T0 needs a pre-handshake gate that does not exist; a QUIC scanner gets an answer today                                                                                                         | none       |
| A9  | Being named is the named peer's choice                | `GAP`           | New sentence from #645; no listing mechanism exists to enforce it, and invites still carry the inviter's addresses (`packages/backend/src/services/share_service/invites.rs`)                       | #577       |
| A10 | Access has no expiry the user can see                 | `GAP`           | The ticket UI prints an expiry date (`packages/web/src/client/components/TicketsTab.tsrx:25-29`, `ShareTicketsPanel.tsrx:102`)                                                                      | #605       |
| A11 | A lapsed grant does not delete the copy               | `UNPROVEN`      | The only lapse machinery is invite/ticket retention (`packages/backend/src/services/invite_retention.rs:4`); no owned-grant lapse path exists to test                                               | none       |
| A12 | kinhive is a polite peer                              | `GAP ⟨partial⟩` | Deny entries are honoured (`packages/backend/src/services/revocation_service.rs:342`) and backoff is jittered (`packages/backend/src/backoff.rs`); there is no limiter or quota on the serving side | #504       |
| A13 | kinhive builds its own protocol on iroh               | `GAP`           | Space state still rides `iroh-docs`; rung 4 is what replaces it                                                                                                                                     | #451       |

## 5. `idea/protocol.md`

| #   | Statement (≤10 words)                      | Verdict         | Anchor                                                                                                                                                                                                                                        | Issue |
| --- | ------------------------------------------ | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| P1  | The owner is the only source of permission | `GAP ⟨partial⟩` | Grants are local and owner-authored (`domain/grant_reducer.rs:3`) and revocation is forward-looking (`AUTH-042`, `specs/authorization.md:231`); but a write edge is authorised on its own, so revoking a peer does not stop its write-forward | none  |
| P2  | Access is held, not asked for              | `ALIGNED`       | Held grants plus projected caches; no per-request owner round trip                                                                                                                                                                            | none  |
| P3  | Helpers stay blind                         | `GAP`           | A join hands over the whole doc including read; there is no holder that holds only ciphertext                                                                                                                                                 | #606  |
| P4  | Holding implies the right to re-offer      | `GAP`           | Serving is derived from grants (`packages/backend/src/sync/content_discovery.rs:23,:131`), not from holding; there is no serve switch                                                                                                         | #606  |
| P5  | Grants last, the wire refreshes            | `GAP ⟨partial⟩` | `WindowRenew` is served on `SPACE_ALPN` (`packages/protocol/src/request.rs:34-39`); the backend has no lapse that stops using, serving and renewing                                                                                           | #451  |
| P6  | A Space is born owned or frozen            | `GAP`           | No frozen kind in the product; the verifier is a library (`packages/protocol/src/frozen.rs`)                                                                                                                                                  | #603  |
| P7  | Nothing is shared unless it is granted     | `GAP ⟨partial⟩` | Per-request blob gating holds; the three channels named under `AUTH-031` still carry identity past the rule (`specs/authorization.md:102`)                                                                                                    | none  |
| P8  | A re-share carries nothing of its origin   | `GAP ⟨partial⟩` | The re-share write edge names the upstream peer; the origin is not on the wire, the edge is                                                                                                                                                   | #604  |
| P9  | A Space's identity does not name its owner | `GAP`           | `SpaceId` is the owner key today (`packages/protocol/src/id.rs:14`); decoupling (`seed → root → K`) is planned, not shipped                                                                                                                   | none  |
| P10 | Backup is pull without read                | `GAP ⟨partial⟩` | `Right::Fetch` exists (`packages/protocol/src/rights.rs:17`); the backend capability is still Read/Write only (`id.rs:80-85`)                                                                                                                 | #606  |

## 6. `idea/read.md`

| #   | Statement                                       | Verdict           | Anchor                                                                                                          | Issue |
| --- | ----------------------------------------------- | ----------------- | --------------------------------------------------------------------------------------------------------------- | ----- |
| R1  | A Space stays in step across devices            | `ALIGNED`         | Mirror sync plus reconciler, with integration tests over three peers                                            | none  |
| R2  | Entry begins with an invitation                 | `ALIGNED`         | Invite issue and redeem (`packages/backend/src/services/share_service/invites.rs`)                              | none  |
| R3  | Joining gives use, not authority                | `ALIGNED`         | Join writes a Read grant; write is a separate ticket mode                                                       | none  |
| R4  | Permission is held, not asked for               | `ALIGNED`         | Same as P2                                                                                                      | none  |
| R5  | Grants are given in pieces, never grow          | `UNPROVEN`        | Selection narrows a share, but no test pins "a held part cannot enlarge itself"                                 | none  |
| R6  | A grant belongs to the peer it was made for     | `ALIGNED`         | Entitlement binding tests (`packages/backend/src/protocol/entitlement_claim.rs`)                                | none  |
| R7  | Access can stop at pull                         | `GAP`             | No pull-only right in the backend; a join implies read                                                          | #606  |
| R8  | A Space's state follows from what happened      | `ALIGNED`         | Event store plus reducers and projections (`packages/backend/src/domain/*_reducer.rs`)                          | none  |
| R9  | A grant can be bounded by use, time, revoke     | `GAP ⟨partial⟩`   | Time and revoke ship; use-bounded claims ship in the entitlement claim; none of it is a grant bound on the wire | #605  |
| R10 | Never: a peer grants in a Space it does not own | `ALIGNED`         | No grant path exists outside the owner's own store                                                              | none  |
| R11 | Never: a ciphertext-only holder receives keys   | `NOT-EXPRESSIBLE` | No ciphertext-only holder exists (see P3)                                                                       | #606  |
| R12 | Never: a stranger learns a Space or node exists | `GAP`             | n0 discovery is unconditional (`startup.rs:146`); the tiered promise has no T0 gate                             | none  |
| R13 | Never: a member sees the owner's other shares   | `ALIGNED`         | Per-Space docs namespace; the API is space-scoped                                                               | none  |
| R14 | Never: a re-share exposes the origin            | `GAP ⟨partial⟩`   | Same edge as P8; the blob path is clean, the write edge is not                                                  | #604  |
| R15 | Never: a revoked member reads what comes after  | `GAP ⟨partial⟩`   | Blob auth closes incoming fetches (`AUTH-042`); the write-forward edge keeps flowing                            | none  |
| R16 | Our own protocol on iroh                        | `GAP`             | `iroh-docs` is still the state plane                                                                            | #451  |
| R17 | Encryption end-to-end, keys travel apart        | `GAP ⟨partial⟩`   | Transport never sees plaintext; the doc secret travels with the join, so "apart" is not structural yet          | #451  |
| R18 | An owned Space has an official history          | `GAP`             | `iroh-docs` merges author writes; there is no owner sequencing and no equivocation detection                    | #451  |
| R19 | Deny-by-default, fail-closed                    | `GAP ⟨partial⟩`   | Fail-closed holds; deny-by-default inherits the `AUTH-031` residue                                              | none  |
| R20 | The owner's authority survives device loss      | `GAP`             | Same missing kit as A4                                                                                          | none  |

## 7. `idea/write.md`

| #   | Statement                                                | Verdict         | Anchor                                                                                                                                                                                                                 | Issue |
| --- | -------------------------------------------------------- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| W1  | The owner, and anyone given write                        | `GAP ⟨partial⟩` | Write ships as an `iroh-docs` share mode granted per ticket (`packages/backend/src/services/share_service/invites.rs:125`, `packages/backend/src/protocol/entitlement_claim.rs:339`); it is not the planned write edge | none  |
| W2  | A writer is also a reader                                | `GAP ⟨partial⟩` | True because the mode is a doc mode; nothing states or tests the rule                                                                                                                                                  | none  |
| W3  | Collaboration exists, and is revocable                   | `GAP ⟨partial⟩` | Ticket revoke exists; a revoked writer's already-replicated writes stay, and the edge keeps forwarding                                                                                                                 | none  |
| W4  | Nothing is official until the owner orders it            | `GAP`           | Any Write peer writes directly to the doc; nothing sequences it (`invites.rs:125`)                                                                                                                                     | #451  |
| W5  | Changes apply, merge without a decision, or return       | `GAP`           | `ConflictKind` carries three fixed arms plus `Unknown` (`packages/backend/src/store/mirror_state/mod.rs:66-80`); no writer-vs-writer class, and writes apply last-writer-wins                                          | none  |
| W6  | [client] A combinable change is combined and resubmitted | `GAP`           | No merge path on the write side                                                                                                                                                                                        | none  |
| W7  | [client] An unapplicable change waits to be reconciled   | `GAP ⟨partial⟩` | Conflicts are recorded and exposed (`packages/backend/src/services/share_service/conflicts.rs`); nothing returns them to a writer as work to resubmit                                                                  | none  |
| W8  | One Space, one shared copy                               | `ALIGNED`       | One doc per Space; no private lanes                                                                                                                                                                                    | none  |
| W9  | A bounded piece, never the whole                         | `GAP ⟨partial⟩` | A write scope exists on the wire (`packages/protocol/src/owned.rs:782,:1027`); the doc mode grants the whole Space                                                                                                     | none  |
| W10 | The bound is on content, never audience                  | `GAP ⟨partial⟩` | One history and one secret per Space; the planned scoped write path is not wired                                                                                                                                       | #451  |
| W11 | Inside its reach, writing is destructive                 | `ALIGNED`       | Overwrite has no undo; history is the only protection                                                                                                                                                                  | none  |
| W12 | Removing what exists is part of write                    | `ALIGNED`       | Reconciler `Delete` plus purge (`packages/backend/src/services/share_service/lifecycle.rs:131-138`)                                                                                                                    | none  |
| W13 | The grant ends; the record stays                         | `GAP ⟨partial⟩` | Revocation stops future writes; the doc keeps what was already written                                                                                                                                                 | none  |
| W14 | Never: a member writes without a grant                   | `ALIGNED`       | Write auth per request                                                                                                                                                                                                 | none  |
| W15 | Never: a writer hands write on                           | `UNPROVEN`      | No test forbids forwarding a ticket; the mode is carried in the invite                                                                                                                                                 | none  |
| W16 | Never: revocation edits what became official             | `ALIGNED`       | History is not rewritten; revocation is forward-looking                                                                                                                                                                | none  |

## 8. `idea/backup.md`

| #   | Statement                                                | Verdict           | Anchor                                                                                                           | Issue |
| --- | -------------------------------------------------------- | ----------------- | ---------------------------------------------------------------------------------------------------------------- | ----- |
| B1  | Bytes, not keys                                          | `GAP`             | A peer that holds the bytes holds the doc secret too (see P3)                                                    | #606  |
| B2  | Keeping a copy is an access level of its own             | `GAP`             | No pull-only level in the backend                                                                                | #606  |
| B3  | Pull-only is a choice only for a peer that could do more | `NOT-EXPRESSIBLE` | No peer can hold without reading today, so the distinction has no subject                                        | #606  |
| B4  | The copy is a copy                                       | `GAP`             | No backup role exists to check the claim against                                                                 | #606  |
| B5  | Holding implies the right to re-offer                    | `GAP`             | Serving follows grants, not holding                                                                              | #606  |
| B6  | A copy has no guest list                                 | `GAP`             | The shipped serve path checks grants (`packages/backend/src/blob_auth.rs`), the opposite of the statement        | #606  |
| B7  | A copy can come home                                     | `GAP`             | No backup path; a mirror can be re-joined, which needs read                                                      | #606  |
| B8  | Holding never becomes sharing                            | `GAP`             | Holding and reading are the same act today                                                                       | #606  |
| B9  | A backup is offered, not asked for                       | `GAP`             | No offer flow                                                                                                    | #606  |
| B10 | In an owned Space, availability is the owner's policy    | `GAP ⟨partial⟩`   | Grants renew in the protocol (`WindowRenew`); no lapse stops serving on the backend side                         | #451  |
| B11 | Holding a copy never stands in for the owner             | `ALIGNED`         | No path gives a holder authority                                                                                 | none  |
| B12 | Continuity with no owner is what the frozen shape buys   | `GAP`             | Frozen kind absent                                                                                               | #603  |
| B13 | The shape is chosen at publication, never added          | `GAP`             | There is no shape yet                                                                                            | #603  |
| B14 | Bytes already held cannot be recalled                    | `ALIGNED`         | Revocation is forward-looking by construction (`AUTH-042`)                                                       | none  |
| B15 | No holder can be made to delete                          | `ALIGNED`         | No protocol path to a remote delete exists                                                                       | none  |
| B16 | [client] A backup copy outlives its grant                | `GAP`             | No backup copy; the reclaim sweep frees unreferenced blobs (`packages/backend/src/services/blob_reclaim.rs:588`) | #606  |
| B17 | [client] We stop serving a lapsed grant                  | `GAP`             | No lapse; serving stops only on remove or revoke                                                                 | #606  |
| B18 | A copy that stops serving cannot be forced back          | `ALIGNED`         | No mechanism can force a node to serve                                                                           | none  |
| B19 | A copy may keep only part of a Space                     | `GAP`             | No partial holding path exists                                                                                   | #606  |
| B20 | There is no measurable promise that a copy exists        | `ALIGNED`         | Nothing displays or claims coverage (`git grep coverage -- packages/web/src` is empty)                           | none  |
| B21 | Never: a pull-only holder receives what decrypts         | `NOT-EXPRESSIBLE` | No pull-only holder (B3)                                                                                         | #606  |
| B22 | Never: holding becomes permission in that Space          | `ALIGNED`         | Holding carries no authority path                                                                                | none  |
| B23 | Never: a backup quietly becomes a second authority       | `ALIGNED`         | Same                                                                                                             | none  |
| B24 | Never: a pull-only peer seeds a new Space                | `GAP ⟨partial⟩`   | A re-share needs the content; today that means read, so the rule holds by accident rather than by design         | #604  |
| B25 | [client] Never show backup we cannot verify              | `ALIGNED`         | No coverage surface exists in the web client                                                                     | none  |

## 9. Counts

| Area          | `ALIGNED` | `GAP`  | `GAP ⟨partial⟩` | `UNPROVEN` | `NOT-EXPRESSIBLE` | Rows   |
| ------------- | --------- | ------ | --------------- | ---------- | ----------------- | ------ |
| `app.md`      | 2         | 8      | 2               | 1          | 0                 | 13     |
| `protocol.md` | 1         | 4      | 5               | 0          | 0                 | 10     |
| `read.md`     | 8         | 5      | 5               | 1          | 1                 | 20     |
| `write.md`    | 5         | 3      | 7               | 1          | 0                 | 16     |
| `backup.md`   | 8         | 13     | 2               | 0          | 2                 | 25     |
| **Total**     | **24**    | **33** | **21**          | **3**      | **3**             | **84** |

The shape of that table is the finding: the read area is the most conformant by share (8 of 20 rows aligned) while `idea/app.md` is the least (2 of 13), and the backup area carries the most `GAP` rows (13 of 25) — the area `idea/` says the product is for.

## 10. The critical path — six increments, ordered by dependency

Order is dependency, not preference: an increment may not start before the ones it lists as a prerequisite are merged. Each gate is observable from a command, not from a document.

**I1 — rung 4: the manifest log and the key service (#451).** Makes W4, R18, R16, A13 true and turns P5, W9, W10 from wire vocabulary into enforcement. Gate: the Space state path no longer reads `iroh-docs`; a bound test shows a reader receives only the manifest its capability covers, and two conflicting owner-signed versions are detectable by a holder. Size: L. Status: card exists, gate is its Canvas.

**I2 — a pull-only capability in the backend, and serving as the holder's own switch (#606).** Makes P10, R7, B1–B9, A11 true and closes the `SpaceCapability` two-value gap. Gate: a peer joined with Fetch-only synchronises the bytes, fails every read attempt, serves them onward, and a test asserts no key material reached it. Size: L. Prerequisite: I1 (selective manifests).

**I3 — the frozen kind: publish, detach, read-only serving (#603).** Makes P6, B12, B13, A1 true. Gate: publish a frozen Space, take the publisher offline, and a holder serves a read-only manifest that a fresh peer verifies and fetches; no expiry, no revocation path exists by construction. Size: L. Prerequisite: I1.

**I4 — identity decoupled from the owner key (`seed → root → K`).** Makes P9 true and is what lets a frozen Space keep an owner-free identity. Gate: a held Space's identity verifies without naming the owner's endpoint key, and a test asserts the two differ. Size: M. Prerequisite: I1 (the certificate chain it lives in). No card.

**I5 — admission before the handshake (T0).** Makes A7, A8, R12 true and removes the largest residue under A6 and P7. Gate: a QUIC scan of the endpoint returns no response packet; `incoming_filter` is installed and a test proves the endpoint ignores an unlisted source before the TLS handshake. Size: M. Independent of I1 — it can run beside the trunk. No card.

**I6 — the write surface: a writer-vs-writer conflict class and the reconcile flow.** Makes W5, W6, W7 true. Gate: two writers change the same file, a conflict row of a new kind is recorded, the UI shows it as waiting to be reconciled, and the merge path resubmits automatically. Size: M. Prerequisite: I1 (owner ordering).

The shortest honest path to "the app behaves as `idea/` says" is I1 → I2 → I3, with I4 after I1, I6 after I1, and I5 in parallel at any point. Everything else in the idea layer is either already aligned or waits on those.

## 11. Two cards and one number

The first draft of this section asked whether the recovery kit or the relay switch belongs "in v1". That frame was wrong, and the owner said so: he does not version the product by labels — the idea layer states what must stay true, a card is either filed and prioritised or it is not, and a claim with no card is simply not implemented yet. So there is one genuine design input and two ordinary cards that need no version boundary:

1. **The per-Space provider-set cap (R5 § 7.9).** A number #461's Canvas needs and the record does not derive. Anchor it on a comparable (comparable systems cap the encoded document, not an element count) or on a product shape (one serving holder per Space by default).
2. **The recovery kit needs a card.** `idea/app.md` states that losing every device does not lose an owned Space, and `git grep -iE 'recovery kit\|succession' -- packages/` is empty, so the claim is false today. That is a card at whatever priority the owner gives it; until it lands, the map keeps calling the claim a `GAP`.
3. **The relay switch needs a card.** Its shape is settled (#645: `off` / `always` / `trusted`, per node, through environment variables). Whether the software ever exposes it is a product decision carried by a card, not a version decision; #577 already tracks it and can stay draft.

## 12. What NOT to do next

These are settled decisions that a reader of this map might be tempted to reopen. Do not:

- add a provider list, or let a peer learn an owned Space's providers from another peer (#645, R10);
- let a third party reveal a peer outside a record that peer signed (#645);
- add a listing field to the frozen envelope (#645);
- make public discovery or publication the default (#645);
- convert a Space's shape after birth, or add a deny/purge path to a frozen Space (GH-539);
- build a byte-keyed path for non-UTF-8 names (owner decision 2026-11-15, DOC-KEY-002);
- display coverage, a mirror count or "safely backed up" before it is measured (`idea/backup.md`);
- promise a revocation recall (`idea/protocol.md`, `AUTH-042`).

## 13. What I checked and found clean

- Non-UTF-8 names are refused at the grammar, consistent with DOC-KEY-002 — no byte-keyed state path to revive.
- Purge refuses to resolve through a symlinked parent, with a bound test (`packages/backend/src/services/share_service/lifecycle/tests.rs`, SPACE-005).
- Conflict rows are never silently absent: every apply failure class writes one, even though the enum cannot represent writer-vs-writer (W5).
- The web client has no coverage or mirror-count surface, so `idea/backup.md`'s "never show backup we cannot verify" holds by absence (B20, B25).
- No infra identifier leaks into this map; every anchor is a repo path.

## 14. Doors left open — do not close by accident

`idea/write.md` and `idea/backup.md` each name doors on purpose. They are not gaps and carry no verdict: writers settling changes among themselves, writing with the owner absent, a Space growing beyond its first pick, co-ownership, partial holding, proof of possession (#564), the replica, who holds a Space's own secret, coverage as a measured product feature, the owner asking a friend for space, the owner hinting where a copy re-serves (opened by #645), the lapse default as a client setting, and storage pooling. Each one's standing constraint is already written in the idea file and is what an implementation must not break while the door stays open.
