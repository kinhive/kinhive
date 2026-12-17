# Idea-layer conformance map — the critical path to implementation

## Status

- State: Analysis complete — a read-only conformance pass over `idea/*.md` against `origin/main`, revised after an Opus review round (brief `03-conformance-map-validation.md`; every correction re-verified against the tree before it was applied).
- Tree: `origin/main` @ `1bdecfc0` (merge of #645), read on 2026-12-14. Every anchor was taken from `git show origin/main:<path>` or `git grep` on that tree, never from the shared checkout.
- Readiness: reported to the owner. Each increment in § 10 is gated by its own Canvas; nothing here is a Canvas.
- Revision: the first draft called `SpaceId` the owner key, treated a write-forward as unrevoked, said there was no pull-only peer for a right-enum reason, and missed that the backend has no content cipher at all. All four were wrong; § 3 carries the corrected picture and the rows are corrected in place.

## 1. Why this exists

The owner's question is "what is the critical path to an app that actually behaves as `idea/` says". The idea layer was written to be true of a product that does not exist yet: it describes held permissions, a pull-only access level, a frozen shape, an owner-ordered history and a recovery kit. Today's binary is a folder mirroring product over `iroh-docs`. A merged docs round leaves no conformance map, so this file is it: one row per idea statement, the tree anchor that satisfies or contradicts it, and the increment that closes the gap.

The map is deliberately blunt, and it prefers a code path over a promise in prose. `spdd/analysis/` is design; it is never cited as an anchor for a shipped verdict.

## 2. Verdicts

| Verdict           | Meaning                                                                                                                                                                                                                                                     |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ALIGNED`         | A shipped mechanism enforces the statement on `origin/main`, cited by path; a spec ID or bound test is named where one exists. A row whose anchor is only a path is enforceable in code but not pinned by a test, and the row shows that by carrying no ID. |
| `GAP ⟨partial⟩`   | Something ships and covers part of the statement; the anchor names what ships and what is missing.                                                                                                                                                          |
| `GAP`             | Nothing in the tree makes the statement true, or the tree contradicts it.                                                                                                                                                                                   |
| `UNPROVEN`        | The mechanism may exist but nothing in the tree pins the statement; no test would fail if it broke, and no mechanism would have to be removed to violate it.                                                                                                |
| `NOT-EXPRESSIBLE` | The statement's subject does not exist in the product yet, so no mechanism can satisfy or violate it.                                                                                                                                                       |

An `Issue` cell of `none` means no card covers the gap — that is a finding, not a formatting choice.

## 3. The headline

Four claims carry most of the distance, and none of them is the one a reader expects:

1. **There is no content cipher in the backend at all.** `git grep -iE 'chacha|aead|aes.?gcm|seal\(|encrypt' -- packages/backend/src` is empty. Blobs are stored and served as plaintext and the join hands over the `iroh-docs` namespace secret, so holding the bytes _is_ reading them. Everything `idea/backup.md` promises about a holder that cannot read is unexpressible today, and #606 is blocked on rung 4 (there are no encrypted pages yet), not on a right enum.
2. **`SpaceId` is not the owner key.** It is the `iroh-docs` `NamespaceId`, converted one-to-one (`packages/backend/src/doc_keys.rs:49-56`); nothing derives it from an owner seed. What does name a peer is the device certificate presented at join (`packages/backend/src/services/join_service.rs:654`) and the invite's address list (`packages/backend/src/services/share_service/invites.rs:132`) — the first is a residue `idea/protocol.md:22` accepts, the second is not named there.
3. **The transport accepts everyone who completes the handshake.** `AuthMode::Open` is the default (`packages/backend/src/auth.rs:9-13`); the incoming gate is `after_handshake` (`auth.rs:244-256`) and it lets every peer through, delegating access to `iroh-docs`. "A node that was not invited does not answer" therefore fails at the transport, and tier T0 is uninstalled rather than unimplementable — the pinned iroh can drop a source before the handshake.
4. **Write hands the write secret to the joiner.** A Write ticket shares the doc `ShareMode::Write` (`invites.rs:124-131`), and a node holding that Space's signing material mints its cycle-0 window (`join_service.rs:638`). Downstream tickets are pinned Read-mode (`AUTH-040`), so write does not _propagate_ as permission — but the key itself is on the joiner's disk, the sharpest custody gap the map found.

## 4. `idea/app.md`

| #   | Statement (≤10 words)                                      | Verdict         | Anchor                                                                                                                                                                                                                                                                         | Issue      |
| --- | ---------------------------------------------------------- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------- |
| A1  | A re-publication may inherit the old one's readership      | `GAP`           | No frozen publication exists; only the receipt verifier ships (`packages/backend/src/protocol/coverage.rs:5` — "Rung 3b holds no frozen publication")                                                                                                                          | #571, #603 |
| A2  | Continuous folder sync, shared as Spaces                   | `ALIGNED`       | Watcher plus reconciler plus mirror sync (`packages/backend/src/services/share_service/mirror_sync.rs`, `packages/backend/src/reconciler/`); no spec ID cited                                                                                                                  | none       |
| A3  | Co-ownership is not designed, and not forbidden            | `ALIGNED`       | One owner per Space; grants are owner-authored (`packages/backend/src/domain/grant_reducer.rs:3`)                                                                                                                                                                              | none       |
| A4  | Losing every device does not lose an owned Space           | `GAP`           | The recovery kit is a design row only (`specs/invariants.md:340`, P-CAP-33); the extended-regex probe `git grep -iE 'recovery kit\| #649                                                                                                                                       | none       |
| A5  | The master secret stays off anything that goes online      | `GAP`           | No master-secret or kit object exists in the tree; nothing holds it, so nothing keeps it offline                                                                                                                                                                               | #649       |
| A6  | Privacy first — deny-by-default, fail-closed               | `GAP ⟨partial⟩` | Fail-closed holds in blob auth; deny-by-default does not: `AuthMode::Open` is the default (`packages/backend/src/auth.rs:9-13`) and `AUTH-031` carries `**Not met:**` (`specs/authorization.md:102`) while still citing #304, closed as completed — stale spec text of its own | none       |
| A7  | A node that was not invited does not answer                | `GAP`           | The only gate is `after_handshake` (`packages/backend/src/auth.rs:244-256`), i.e. after the TLS handshake, and it accepts in `Open` mode; no `incoming_filter` is installed (`packages/backend/src/startup.rs:146`)                                                            | none       |
| A8  | Existence privacy is tiered, its residue named             | `GAP`           | Tier T0 needs the pre-handshake filter and the publication switch together (R8 § 14.6 R7); neither is installed                                                                                                                                                                | #461       |
| A9  | Being named is the named peer's choice                     | `GAP`           | New sentence from #645; no listing mechanism exists to enforce it, and the gossip `Join` still reveals a downstream node id (`AUTH-031`, `specs/authorization.md:102`)                                                                                                         | #461       |
| A10 | Access has no expiry the user can see                      | `GAP`           | The ticket UI prints an expiry date (`packages/web/src/client/components/TicketsTab.tsrx:25-29`, `ShareTicketsPanel.tsrx:102`)                                                                                                                                                 | #605       |
| A11 | A lapsed grant does not delete the copy                    | `UNPROVEN`      | The only lapse machinery is invite/ticket retention (`packages/backend/src/services/invite_retention.rs:4`); no owned-grant lapse path exists to test                                                                                                                          | none       |
| A12 | kinhive is a polite peer                                   | `GAP ⟨partial⟩` | Deny entries are honoured (`packages/backend/src/services/revocation_service.rs:342`) and backoff is jittered (`packages/backend/src/backoff.rs`); there is no limiter or quota on the serving side                                                                            | #504       |
| A13 | kinhive builds its own protocol on iroh                    | `GAP`           | `iroh-docs` and `iroh-gossip` still carry the Space; retiring them is rung 5, which #451 explicitly scopes out                                                                                                                                                                 | #647       |
| A14 | Publishing the same content again does not connect the two | `GAP`           | With no cipher and content-addressed plaintext blobs, identical content yields the same hash and is linkable across Spaces                                                                                                                                                     | none       |

## 5. `idea/protocol.md`

| #   | Statement                                  | Verdict         | Anchor                                                                                                                                                                                                                                                                        | Issue |
| --- | ------------------------------------------ | --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| P1  | The owner is the only source of permission | `ALIGNED`       | Grants are local and owner-authored (`AUTH-016`, `specs/authorization.md:108`); a local removal revokes the edges it issued in the same batch (`AUTH-043`, `:119`, two bound tests). `AUTH-037` keeps upstream revocation off downstream edges by design                      | none  |
| P2  | Access is held, not asked for              | `ALIGNED`       | Held grants plus projected caches; no per-request owner round trip                                                                                                                                                                                                            | none  |
| P3  | Helpers stay blind                         | `GAP`           | No content cipher exists (§ 3.1) and the join hands over the doc secret, so a holder of bytes can read them; there is no blind-holder path                                                                                                                                    | #606  |
| P4  | Holding implies the right to re-offer      | `GAP ⟨partial⟩` | A reader already serves what it holds (`AUTH-017`, `specs/authorization.md:100`) and providers are picked from grants (`packages/backend/src/sync/content_discovery.rs:23,:131`); a Fetch-only holder has no capability, and serving is not a switch                          | #606  |
| P5  | Grants last, the wire refreshes            | `GAP ⟨partial⟩` | `WindowRenew` is served on `SPACE_ALPN` (`packages/protocol/src/request.rs:34-39`); the backend has no lapse that stops using, serving and renewing                                                                                                                           | #451  |
| P6  | A Space is born owned or frozen            | `GAP`           | No frozen kind in the product; the verifier is a library (`packages/protocol/src/frozen.rs`)                                                                                                                                                                                  | #603  |
| P7  | Nothing is shared unless it is granted     | `GAP ⟨partial⟩` | Per-request blob gating holds; the three channels named in `AUTH-031` still carry identity past the rule (`specs/authorization.md:102`)                                                                                                                                       | none  |
| P8  | A re-share carries nothing of its origin   | `GAP ⟨partial⟩` | The re-share write edge names the upstream peer (`AUTH-039`); the origin is not on the wire, the edge is                                                                                                                                                                      | #604  |
| P9  | A Space's identity does not name its owner | `GAP ⟨partial⟩` | `SpaceId` is a namespace id, not the owner key (`packages/backend/src/doc_keys.rs:49-56`), so the id is clean; the device certificate (`join_service.rs:654`) and the invite's addresses (`invites.rs:132`) name a peer beyond the two residues `idea/protocol.md:22` accepts | none  |
| P10 | Backup is pull without read                | `GAP`           | `Right::Fetch` exists (`packages/protocol/src/rights.rs:17`) but the backend capability is Read/Write only (`packages/protocol/src/id.rs:80-85`) and there is nothing encrypted to pull safely                                                                                | #606  |

## 6. `idea/read.md`

| #   | Statement                                         | Verdict           | Anchor                                                                                                                                                              | Issue |
| --- | ------------------------------------------------- | ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| R1  | A Space stays in step across devices              | `ALIGNED`         | Mirror sync plus reconciler, with integration tests over three peers; no spec ID cited                                                                              | none  |
| R2  | Entry begins with an invitation                   | `ALIGNED`         | Invite issue and redeem (`packages/backend/src/services/share_service/invites.rs`)                                                                                  | none  |
| R3  | Joining gives use, not authority                  | `ALIGNED`         | Join writes a Read grant; write is a separate ticket mode                                                                                                           | none  |
| R4  | Permission is held, not asked for                 | `ALIGNED`         | Same as P2                                                                                                                                                          | none  |
| R5  | Grants are given in pieces, never grow            | `UNPROVEN`        | Selection narrows a share, but no test pins "a held part cannot enlarge itself"                                                                                     | none  |
| R6  | A grant belongs to the peer it was made for       | `ALIGNED`         | Entitlement binding tests (`packages/backend/src/protocol/entitlement_claim.rs`)                                                                                    | none  |
| R7  | Access can stop at pull                           | `GAP`             | No pull-only capability in the backend; a join implies read                                                                                                         | #606  |
| R8  | A Space's state follows from what happened        | `ALIGNED`         | Event store plus reducers and projections (`packages/backend/src/domain/*_reducer.rs`)                                                                              | none  |
| R9  | A grant can be bounded by use, time, revoke       | `GAP ⟨partial⟩`   | Time and revoke ship; use-bounded claims ship in the entitlement claim; none of it is a grant bound on the wire                                                     | #605  |
| R10 | Never: a peer grants in a Space it does not own   | `ALIGNED`         | Downstream tickets are Read-mode at every hop (`AUTH-040`, two bound tests); authority never propagates. Residue: a Write joiner holds the signing material (§ 3.4) | none  |
| R11 | Never: a ciphertext-only holder receives keys     | `NOT-EXPRESSIBLE` | No ciphertext-only holder exists (see P3)                                                                                                                           | #606  |
| R12 | Never: a stranger learns a Space or node exists   | `GAP`             | `presets::N0` is unconditional (`packages/backend/src/startup.rs:146`) and the post-handshake gate accepts in `Open` mode (`auth.rs:244-256`)                       | none  |
| R13 | Never: a member sees other shares, or who owns it | `GAP ⟨partial⟩`   | Shares are per-namespace; the second half does not hold — the device certificate names a peer at join (`join_service.rs:654`)                                       | none  |
| R14 | Never: a re-share exposes the origin              | `GAP ⟨partial⟩`   | Same edge as P8; the blob path is clean, the write edge is not                                                                                                      | #604  |
| R15 | Never: a revoked member reads what comes after    | `GAP ⟨partial⟩`   | `AUTH-043` revokes the edges a removal issued; the residue is docs metadata in `Open` mode and the per-hash blob gate (`AUTH-031`)                                  | none  |
| R16 | Our own protocol on iroh                          | `GAP`             | `iroh-docs` is still the state plane; retiring it is rung 5 and has no card                                                                                         | #647  |
| R17 | Encryption end-to-end, keys travel apart          | `GAP`             | There is no content cipher at all (`packages/backend/src` probe empty); transport encryption does not make the content plane end-to-end                             | #451  |
| R18 | An owned Space has an official history            | `GAP`             | `iroh-docs` merges author writes; there is no owner sequencing and no equivocation detection (R5 Phase 4, scoped out of #451)                                       | #648  |
| R19 | Deny-by-default, fail-closed                      | `GAP ⟨partial⟩`   | Fail-closed holds; `AuthMode::Open` is the default, so deny-by-default does not (`auth.rs:9-13`)                                                                    | none  |
| R20 | The owner's authority survives device loss        | `GAP`             | Same missing kit as A4                                                                                                                                              | #649  |

## 7. `idea/write.md`

| #   | Statement                                                | Verdict         | Anchor                                                                                                                                                                                                                                                                  | Issue |
| --- | -------------------------------------------------------- | --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| W1  | The owner, and anyone given write                        | `GAP ⟨partial⟩` | Write ships as an `iroh-docs` share mode granted per ticket (`packages/backend/src/services/share_service/invites.rs:125`, `packages/backend/src/protocol/entitlement_claim.rs:339`); the ticket also hands over the write secret, and it is not the planned write edge | none  |
| W2  | A writer is also a reader                                | `GAP ⟨partial⟩` | True because the mode is a doc mode; nothing states or tests the rule                                                                                                                                                                                                   | none  |
| W3  | Collaboration exists, and is revocable                   | `GAP ⟨partial⟩` | Revoke removes the ticket and `AUTH-043` revokes the edges it issued; what already replicated stays, and the ticket is a whole-Space mode                                                                                                                               | none  |
| W4  | Nothing is official until the owner orders it            | `GAP`           | Any Write holder writes directly to the doc; owner sequencing is R5 Phase 4, which #451 scopes out, and it has no story                                                                                                                                                 | #648  |
| W5  | Changes apply, merge without a decision, or return       | `GAP`           | `ConflictKind` carries three fixed arms plus `Unknown` (`packages/backend/src/store/mirror_state/mod.rs:66-80`); no writer-vs-writer class, and writes apply last-writer-wins                                                                                           | #650  |
| W6  | [client] A combinable change is combined and resubmitted | `GAP`           | No merge path on the write side                                                                                                                                                                                                                                         | #650  |
| W7  | [client] An unapplicable change waits to be reconciled   | `GAP ⟨partial⟩` | Conflicts are recorded and exposed (`packages/backend/src/services/share_service/conflicts.rs`); nothing returns them to a writer as work to resubmit                                                                                                                   | none  |
| W8  | One Space, one shared copy                               | `ALIGNED`       | One doc per Space; no private lanes                                                                                                                                                                                                                                     | none  |
| W9  | A bounded piece, never the whole                         | `GAP ⟨partial⟩` | A write scope exists on the wire (`packages/protocol/src/owned.rs:782,:1027`); the doc mode grants the whole Space                                                                                                                                                      | #451  |
| W10 | The bound is on content, never audience                  | `GAP ⟨partial⟩` | One history and one secret per Space; the planned scoped write path is not wired                                                                                                                                                                                        | #451  |
| W11 | Inside its reach, writing is destructive                 | `ALIGNED`       | Overwrite has no undo; history is the only protection                                                                                                                                                                                                                   | none  |
| W12 | Removing what exists is part of write                    | `ALIGNED`       | Reconciler `Delete` plus purge (`packages/backend/src/services/share_service/lifecycle.rs:131-138`)                                                                                                                                                                     | none  |
| W13 | The grant ends; the record stays                         | `GAP ⟨partial⟩` | Revocation stops future writes and revokes the edge (`AUTH-043`); the doc keeps what was already written                                                                                                                                                                | none  |
| W14 | Never: a member writes without a grant                   | `ALIGNED`       | Write auth per request                                                                                                                                                                                                                                                  | none  |
| W15 | Never: a writer hands write on                           | `ALIGNED`       | Every ticket minted at any hop is Read-mode at the transport (`AUTH-040`, bound test `every_re_share_ticket_is_read_mode_at_the_transport_layer`). Residue: the write secret itself is handed over (§ 3.4)                                                              | none  |
| W16 | Never: revocation edits what became official             | `ALIGNED`       | History is not rewritten; revocation is forward-looking                                                                                                                                                                                                                 | none  |

## 8. `idea/backup.md`

| #   | Statement                                                | Verdict           | Anchor                                                                                                                                 | Issue |
| --- | -------------------------------------------------------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| B1  | Bytes, not keys                                          | `GAP`             | No content cipher, and the join hands over the doc secret (§ 3.1)                                                                      | #606  |
| B2  | Keeping a copy is an access level of its own             | `GAP`             | No pull-only level in the backend                                                                                                      | #606  |
| B3  | Pull-only is a choice only for a peer that could do more | `NOT-EXPRESSIBLE` | No peer can hold without reading today, so the distinction has no subject                                                              | #606  |
| B4  | The copy is a copy                                       | `GAP`             | No backup role exists to check the claim against                                                                                       | #606  |
| B5  | Holding implies the right to re-offer                    | `GAP ⟨partial⟩`   | A reader serves what it holds (`AUTH-017`); a Fetch-only holder cannot, and serving is not a switch                                    | #606  |
| B6  | A copy has no guest list                                 | `GAP`             | The shipped serve path checks grants (`packages/backend/src/blob_auth.rs`), the opposite of the statement                              | #606  |
| B7  | A copy can come home                                     | `GAP`             | No backup path; a mirror can be re-joined, which needs read                                                                            | #606  |
| B8  | Holding never becomes sharing                            | `GAP`             | Holding and reading are the same act today (§ 3.1)                                                                                     | #606  |
| B9  | A backup is offered, not asked for                       | `GAP`             | No offer flow                                                                                                                          | #606  |
| B10 | In an owned Space, availability is the owner's policy    | `GAP ⟨partial⟩`   | Grants renew in the protocol (`WindowRenew`); no lapse stops serving on the backend side                                               | #451  |
| B11 | Holding a copy never stands in for the owner             | `ALIGNED`         | No path gives a holder authority                                                                                                       | none  |
| B12 | Continuity with no owner is what the frozen shape buys   | `GAP`             | Frozen kind absent                                                                                                                     | #603  |
| B13 | The shape is chosen at publication, never added          | `GAP`             | There is no shape yet                                                                                                                  | #603  |
| B14 | Bytes already held cannot be recalled                    | `ALIGNED`         | Revocation is forward-looking by construction (`AUTH-042`, `specs/authorization.md:231`)                                               | none  |
| B15 | No holder can be made to delete                          | `ALIGNED`         | No protocol path to a remote delete exists                                                                                             | none  |
| B16 | [client] A backup copy outlives its grant                | `GAP`             | No backup copy exists, and the reclaim sweep frees blobs no live document references (`packages/backend/src/services/blob_reclaim.rs`) | #606  |
| B17 | [client] We stop serving a lapsed grant                  | `GAP`             | No lapse; serving stops only on remove or revoke                                                                                       | #606  |
| B18 | A copy that stops serving cannot be forced back          | `ALIGNED`         | No mechanism can force a node to serve                                                                                                 | none  |
| B19 | A copy may keep only part of a Space                     | `GAP`             | No partial holding path exists                                                                                                         | #606  |
| B20 | There is no measurable promise that a copy exists        | `ALIGNED`         | Nothing displays or claims coverage (`git grep coverage -- packages/web/src` is empty)                                                 | none  |
| B21 | Never: a pull-only holder receives what decrypts         | `NOT-EXPRESSIBLE` | No pull-only holder (B3)                                                                                                               | #606  |
| B22 | Never: holding becomes permission in that Space          | `ALIGNED`         | Holding carries no authority path                                                                                                      | none  |
| B23 | Never: a backup quietly becomes a second authority       | `ALIGNED`         | Same                                                                                                                                   | none  |
| B24 | Never: a pull-only peer seeds a new Space                | `NOT-EXPRESSIBLE` | No pull-only peer exists; the rule has no subject to constrain                                                                         | #604  |
| B25 | [client] Never show backup we cannot verify              | `ALIGNED`         | No coverage surface exists in the web client                                                                                           | none  |

## 9. Counts

| Area          | `ALIGNED` | `GAP`  | `GAP ⟨partial⟩` | `UNPROVEN` | `NOT-EXPRESSIBLE` | Rows   |
| ------------- | --------- | ------ | --------------- | ---------- | ----------------- | ------ |
| `app.md`      | 2         | 9      | 2               | 1          | 0                 | 14     |
| `protocol.md` | 2         | 3      | 5               | 0          | 0                 | 10     |
| `read.md`     | 7         | 6      | 5               | 1          | 1                 | 20     |
| `write.md`    | 6         | 3      | 7               | 0          | 0                 | 16     |
| `backup.md`   | 8         | 12     | 2               | 0          | 3                 | 25     |
| **Total**     | **25**    | **33** | **21**          | **2**      | **4**             | **85** |

The shape of that table is the finding: the read area is the most conformant by share (7 of 20 rows aligned) while `idea/app.md` is the least (2 of 14), and the backup area carries the most `GAP` rows (12 of 25) — the area `idea/` says the product is for.

## 10. The critical path — eight increments, ordered by dependency

Order is dependency, not preference: an increment may not start before the ones it lists as a prerequisite are merged. Each gate is observable from a command or a test, not from a document. The first draft collapsed rungs 4 and 5 and treated owner-sequenced writes as part of rung 4; #451's own `## Scope out` excludes both, so they are separate increments with their own cards (#647 and #648).

**I1 — rung 4: the manifest log and the key service (#451).** Delivers the encrypted manifest plane and the key release every later increment rests on. Gate: the Space state path stores an encrypted manifest whose pages a Fetch-only holder can carry without the key, and a reader receives only the manifest its capability covers. Size: L. Status: card exists, gate is its Canvas.

**I2 — rung 5: retire `iroh-docs` and `iroh-gossip`.** Makes R16 and A13 true. Gate: neither crate appears in the backend's dependency graph and the Space state is served from the manifest log alone. Size: L. Prerequisite: I1. Card: #647 — #451 scopes it out.

**I3 — owner-sequenced writes (R5 Phase 4).** Makes W4 and R18 true and W9's bound enforceable. Gate: a write from a peer is not part of the Space's history until the owner's side sequences it, and a bound test shows a second writer's conflicting version is refused rather than merged. Size: L. Prerequisite: I1. Card: #648.

**I4 — Fetch-only offer flow, UI and serving as the holder's own switch (#606).** Makes P3, P4, P10, R7, B1–B9 true; the service-layer Fetch-only grant level lands in rung 4 (#451). Gate: a peer joined with Fetch-only holds the bytes, fails every read attempt against a real cipher, serves them onward, and a test asserts no key material reached it. Size: L. Prerequisite: I1 (there is nothing encrypted to fetch before it).

**I5 — the frozen kind: publish, detach, read-only serving (#603).** Makes P6, B12, B13, A1 true. Gate: publish a frozen Space, take the publisher offline, and a holder serves a read-only manifest a fresh peer verifies and fetches. Size: L. Prerequisite: I1.

**I6 — the recovery kit, with the identity chain it needs.** Makes A4, A5, R20 true and settles whether `seed → root → K` replaces the current namespace-secret join. Gate: a Space restored from the kit alone, on a fresh device, keeps its identity and content, and a test asserts the kit is the only path that can. Size: L. Card: #649.

**I7 — admission before the handshake, with the publication switch.** Makes A7, A8, R12 true and removes the largest residue under A6, P7, R19. Gate: a QUIC scan of the endpoint returns no response packet, and the publication switch defaults to off. Size: M. Prerequisite: none, but it ships with the publish plan #461 carries. Card: #461.

**I8 — the write surface: a writer-vs-writer conflict class and the reconcile flow.** Makes W5, W6, W7 true. Gate: two writers change the same file, a conflict row of a new kind is recorded, the UI shows it as waiting to be reconciled, and the merge path resubmits. Size: M. Prerequisite: I3. Card: #650.

The shortest honest path to "the app behaves as `idea/` says" is I1 → I2 / I3 / I4 / I5, with I6 and I7 in parallel. Everything else in the idea layer is either already aligned or waits on those.

## 11. One number, two cards

The first draft asked whether the recovery kit or the relay switch belongs "in v1". That frame was wrong, and the owner said so: he does not version the product by labels — the idea layer states what must stay true, a card is either filed and prioritised or it is not, and a claim with no card is simply not implemented yet. One genuine number and two ordinary cards:

1. **The per-Space provider-set cap (R5 § 7.9).** Recorded **Open** there; R8 places its decision with the **Phase 2 canvas** (§ 13.4) and its measurement in Phase 6 (§ 8 readiness), so #461 is not its owner. Since #645 moved provider records to publicly listed frozen Spaces only, the cap now bounds that later shape. Anchor it on a comparable (comparable systems cap the encoded document, not an element count) or on a product shape (one serving holder per Space by default).
2. **The recovery kit has a card (#649).** `idea/app.md` states that losing every device does not lose an owned Space and the tree has no kit, so the claim is false today; the card carries it at whatever priority the owner gives it, and until it lands the map keeps calling the claim a `GAP`.
3. **The relay switch needs a card.** Its shape is recorded in R8 § 14.6 R7: the runtime plan replaces `presets::N0` with a relay mode (`off` / `always` / `trusted`) and a publication switch, both defaulting to the private setting, landing in `specs/endpoint-runtime.md` with the code PR #461 names. Whether the software ever exposes the switch is a product decision carried by a card; #577 tracks it and can stay draft.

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
- A local removal does revoke the re-share edges it issued, in one batch, with two bound tests (`AUTH-043`, `specs/authorization.md:119`) — the older note that a revocation never reaches a write-forward is stale.
- Downstream tickets are Read-mode at every hop, pinned by `AUTH-040` — write authority does not propagate, even though the write secret does.
- The web client has no coverage or mirror-count surface, so `idea/backup.md`'s "never show backup we cannot verify" holds by absence (B20, B25).
- No infra identifier leaks into this map; every anchor is a repo path.

## 14. Doors left open — do not close by accident

`idea/write.md` and `idea/backup.md` each name doors on purpose. They are not gaps and carry no verdict: writers settling changes among themselves, writing with the owner absent, a Space growing beyond its first pick, co-ownership, partial holding, proof of possession (#564), the replica, who holds a Space's own secret, coverage as a measured product feature, the owner asking a friend for space, the owner hinting where a copy re-serves (opened by #645), the lapse default as a client setting, and storage pooling. Each one's standing constraint is already written in the idea file and is what an implementation must not break while the door stays open.
