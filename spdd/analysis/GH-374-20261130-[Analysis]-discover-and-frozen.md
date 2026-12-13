# Analysis: Discover — what the right authorizes, and whether it applies to a frozen Space

| Field      | Value                                                                                                     |
| ---------- | --------------------------------------------------------------------------------------------------------- |
| ID         | GH-374-20261130                                                                                           |
| Date       | 2026-11-30                                                                                                |
| Type       | Analysis — design record only (docs, no code, no `specs/` rules, nothing compiles)                        |
| Title      | Discover — what the right authorizes, and whether it applies to a frozen Space                            |
| Status     | Active — a draft for owner review, not a settled spec                                                     |
| Stacked on | R8 (`GGQPA-XXX-202610300057`), the frozen-Space record (`GH-539`), the rung-3a rework (`GH-374-20261127`) |

## Status

- State: Active
- Readiness: analysis complete; the owner chose (b) for frozen offers on 2026-11-30 (§ 6) and withdrew Discover from the owner-minted vocabulary (§ 7). Catalog admission and default remain with #308
- Source: #374 (owner question, 2026-11-30), after the owner chose the full rights vocabulary for the owned window

## 1. Definition

The owner chose option A on 2026-11-30: the owned window encodes the full owner-minted vocabulary from the start, and a right that no implemented operation uses is refused at dispatch. Discover is the member of that vocabulary whose meaning was least settled, which is why it is analysed here — and it was withdrawn from that vocabulary later the same day (§ 7); this record keeps the analysis that led there.

The vocabulary row says **Discover** means "See that a Space exists and ask for access (catalog)"; it implies nothing, is minted by the **Owner**, usually held by a **trusted peer**, and releases no keys (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:488-496`). The diagram calls it a "catalog entry" minted by the owner (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:513-519`). Its nearest current analogue is per-Space `can_discover`: "grantee can learn about granter's existence on this space" (`packages/backend/src/domain/trust_reducer.rs:23-28`; `specs/authorization.md:326-329`).

So it is **both per-Space and a catalog-query right, narrowly**. Each grant is anchored to one Space and holder (`spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:123-131`); a catalog query may aggregate the per-Space entries visible to that holder. It is not a global query privilege, content read, byte access, or provider-liveness oracle. A non-holder receives denial without payload and cannot distinguish "unknown Space" from "not authorised" (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:457-459`).

Two catalogs must not be collapsed:

- **#308, offered Spaces:** which Spaces a peer offers me before acceptance. This matches the vocabulary row most directly; the living spec already names an "Offered-Space catalog" (`specs/authorization.md:357-360`). #308 is open, `state:draft`; its draft answer carries Space id, optional label and offered capabilities — no file names, hashes or sizes before acceptance. Its admission note uses `can_access` or space-specific trust: living-trust vocabulary, not yet a post-R8 owned-window gate.
- **#212, per-content catalog:** which content of Space `S` I can fetch from a node. R8 maps Story 98 to "the Discover right on the Space ALPN" (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1838`) and says it is "derived from Discover capabilities" (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:547`), but rung 3a says Fetch lets a holder learn heads, catalog entries and content hashes (`spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:129`). #212 is open, `state:blocked`; its Q4 leaves the content-catalog gate — Discover, Fetch, or both — undecided.

The settled core is therefore existence/offered-access visibility; whether Discover also gates the content catalog is unresolved. Discover is mechanically revocable like other owned-window rights: windows are finite, renewal is by grant line, and revocation closes the line (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:473-478`; `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1710-1725`). Verification checks holder/TLS equality, expiry and the deny list (`spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:131`). Its information effect is not revocable: a holder who has learned the Space anchor cannot be made to forget it.

## 2. The operation

The concrete planned operation is a **catalog `rpc` on the Space ALPN**, not subscribe or head announcement. The migration plan says "Catalog (Story 98, #212) as a Space ALPN `rpc`, not a new ALPN," held until the ALPN skeleton exists (`spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md:185-186`), and the owner decided that placement (`spdd/analysis/GGQPA-XXX-202611102122-[Analysis]-protocol-and-module-split.md:330`). R8's control-plane list also includes catalog beside subscribe, head/page fetch, key release and writes (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:897-904`). No separate access-request variant appears in that list, so "ask for access" is a consequence of visibility rather than a wire authority; the existing grant endpoints are operator-local HTTP routes (`packages/backend/src/routes.rs:238-242`).

Head subscription/quorum read is a separate control variant (`spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:50`). It serves a Fetch/Read holder's synchronization metadata, which rung 3a assigns to Fetch (`spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:129`). Requiring Discover there would wrongly deny synchronization to a Fetch holder without catalog visibility.

No catalog operation exists on `main`. The protocol crate exports only `id` plus three identity items (`packages/protocol/src/lib.rs:8-10`); `SpaceCapability` has only `Read` and `Write` (`packages/protocol/src/id.rs:80-85`). `WIRE.md` is a stub although it names `/kinhive/space/0` (`packages/protocol/WIRE.md:1-27`). The router mounts blobs, gossip, docs, entitlement-claim and reshare-write, not `/kinhive/space/0` (`packages/backend/src/startup.rs:236-258`). A search for `catalog`/`SpaceRequest` in `packages/protocol` and `packages/backend/src` found no implementation (negative result, verified in this worktree). `/api/trust/discoverable` is a local projection read, not a remote protocol (`packages/backend/src/services/trust_service.rs:443-490`); `/api/contentProviders` likewise reports local provider statistics (`packages/backend/src/handlers/meta.rs:116-138`). TRUST-006 is explicitly "Not met" on the wire (`specs/authorization.md:331-338`).

In the rung-3a artefact model, Discover therefore sits as an unused owned-window right until rung 3b/#212/#308: once encoded it can be verified, renewed and revoked, but no operation consumes it. Under the owner's full-vocabulary choice it is a correctly named placeholder, not authority; dispatch still fails closed when the presented right is insufficient or unused (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:457-459`; `spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:131-135`).

## 3. Existence privacy

The product posture is deny-by-default, no open discovery, silence for uninvited probes, and tiered existence privacy (`idea/app.md:30-37`). T0 publishes no discovery record and uses an allowlist; T1 is an OS-level knock; T2 uses a capability-derived ClientHello knock token; T3 uses an out-of-band shared secret (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1426-1448`).

Discover is not public discovery and does not make a node reachable. It is a deliberate edge-scoped exception: yes, it can reveal a Space the holder could not otherwise name, because that is its purpose (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:495`). But a pure Discover holder may still be unable to knock at T2, whose token derives from Fetch/Serve; a new invitee needs a first-contact token or allowlist entry (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:1430-1448`). Whatever catalog Discover is finally chosen to gate, it is not the contact mechanism.

The owner already knows to whom it minted Discover. What the owner or answering node learns later is use — which TLS-authenticated holder queried, and when — because verification is holder-bound (`spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:116`, `:131`). Passive possession is invisible. #212 requires catalog requests and denials to be auditable.

#461 records public discovery as off by default, but leaves provider hints, T0's meaning for providers, and whether `can_discover` gates the wire undecided. That is provider/member discovery, not Space-existence authorization. Implementation is also not yet private-by-default: n0 discovery is hardcoded (`packages/backend/src/startup.rs:136-147`; `specs/endpoint-runtime.md:9-13`).

## 4. Frozen Spaces

A frozen Space has no head chain, epochs, purge, quorum freshness, lease or deny list (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:3238`). Its envelope is `{space: K, kind: frozen, root: R, issued_at, signature}`, signed by `K` (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:83-99`). Its receipt carries Fetch always and Read only when key material was released (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:123-136`). After publication, ciphertext and manifest-key material are bearer artefacts; the receipt binds consent, not access, and serving is local policy (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:177-185`).

Discover **as an owner-minted right** therefore does not survive freeze: no authority remains to mint, renew or revoke it, and no owner remains to learn who asks; only the serving holder sees a query. Strictly, the envelope authenticates the publication; ciphertext hashes admit fetches and the manifest key admits reading (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:177-185`). A catalog entry is therefore rendezvous metadata, not admission. Findability can survive only as a serving holder's local offer, consistent with "holding implies the right to re-offer" (`idea/protocol.md:12-16`). The frozen record keeps this door implementable: a trusted peer asks which Spaces it is offered; the frozen offer is the node's local serve-list entry and the payload is the bearer bundle, with no mint or `K` involvement (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:230-236`). That is a door kept open, not a finished admission design.

A catalog key of `K` alone is insufficient. Membership is in `(K, R)`: two frozen bundles can share `K`, and the second is a different publication, never a version to merge (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:113-115`).

| Option                                           | Consequences                                                                                                                                                                          | Cost / verdict                                                                                                                                                                                                                           |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| (a) Owned-only Discover; frozen only out of band | Clean authority model; strongest existence privacy.                                                                                                                                   | Declines, at least for now, a door the frozen record explicitly keeps implementable (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:230-236`). Legitimate only if the owner accepts weaker holder-to-holder distribution. |
| (b) Receipt-free frozen existence entry          | The entry advertises a local offer; it is not a grant and creates no authority. It has to identify `(K, R)` (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:113-115`). | Existence leaks to every peer the serving node allows to query; the leak cannot be recalled. Best fit if listing is explicit and trusted-peer-scoped; constant-shaped responses are #308 semantics. **Recommended.**                     |
| (c) One generic Discover over both kinds         | One vocabulary and dispatch rule.                                                                                                                                                     | False uniformity: frozen receipts carry only Fetch/Read (`spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md:123-136`), and no owner remains to mint or revoke Discover. Reject.                                               |
| (d) No catalog in rung 3a; defer to #212         | Matches the rung split: no concrete request discriminants in 3a; catalog belongs to 3b (`spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:44-54`).            | Correct sequencing, not a semantic answer. Adopt regardless.                                                                                                                                                                             |

## 5. Recommendation

Choose **(b), narrowly** — _the owned half of this recommendation was superseded on 2026-11-30, see § 7_: keep the frozen half, and let a frozen Space appear in the pull catalog as a distinct receipt-free **frozen offer** carrying the envelope, keyed by the `(K, R)` pair it commits to. The entry means "this node offers this publication," never "the publication granted you access." Implement no catalog in rung 3a (`spdd/analysis/GH-374-20261127-[Analysis]-rung-3a-planes-and-artefacts.md:44-54`).

If wrong, the cost is irreversible existence disclosure to peers the serving node chose to answer, plus a wire-entry shape that may need retirement. The reverse choice preserves privacy but gives up the frozen browse door.

Rejecting generic frozen Discover follows from the frozen record. The positive policy does **not** fully follow: the frozen record keeps browsing implementable but does not define the trusted-peer anchor or default, and #308's trust-state admission is not yet translated into post-R8 rights. That needs owner/card confirmation: catalog admission/default in #308, provider reachability and T0 in #461, and the Discover-versus-Fetch content-catalog gate in #212.

## 6. Owner answer

**Chosen: (b), narrowly, on 2026-11-30.** A frozen Space may appear in the pull catalog as a distinct receipt-free `frozen offer` carrying the envelope, keyed by `(K, R)`. The owned side was resolved separately in § 7, and no catalog is implemented in rung 3a.

- **What it settles:** the frozen kind gets no Discover right. A frozen Space becomes findable through a node's local offer, not through a grant, and the envelope authenticates the publication while the hashes admit the fetches.
- **What it leaves open, deliberately:** who may ask a node for its offers, and the default posture — off, trusted peers only, or an allowlist. That is #308's admission design, with #461 supplying provider reachability and the T0 meaning.
- **Accepted cost:** existence disclosure is irreversible. A peer that has learned `(K, R)` cannot be made to forget it, so the boundary is who is allowed to query, not a recall mechanism. This is why the offer is a per-peer local policy and never a Space-wide broadcast.
- **What the offer carries:** the answering node's own serve-list entry. A publicly listed frozen Space would additionally publish a provider record signed by that node's endpoint key; public listing, and the separate endpoint T0 requires for it, are deferred to the public flip (#461).

## 7. Owner decision — Discover withdrawn (2026-11-30)

A second, adversarial review (claude-opus-5.5, 2026-11-30) put the owned half of the question directly: what does an owner-minted Discover stop that the serving node's own policy does not? Its answer was "nothing beyond a liberal honest holder", and the owner withdrew the right: "na razie wycofujemy".

- **Issuer and verifier are the same party.** In the owned case the node answering the catalog belongs to the owner, so the grant is policy wearing a capability's shape.
- **A third-party holder would have to enforce the owner's will** on a channel R8 never assumes; R8 does not let the owner forbid Serve either (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:501`).
- **The attacks are not stopped by the grant anyway.** A malicious or coerced holder ignores the check, revocation after `(K, R)` is known changes nothing operationally, and provider advertising is governed by the hash and the activation toggle.
- **The one real case has a cheaper answer.** A liberal, honest holder listing everything it serves is stopped at zero cost by the default rule: an owned Space is listed only by the owner's own nodes, and a holder does not list an owned Space it does not own.

Consequences:

- **R8 § 5.5 is superseded on this row**, and so is the vocabulary bullet in R8's summary (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:30`), which still lists five rights. The owner-minted vocabulary is Fetch, Read and Write. Catalog visibility is the serving node's policy, and the default rule above is what keeps it from becoming peer-to-peer metadata propagation.
- **`Store` is not a grant and never enters an owned window.** It is a contract over the provider's own disk — quota, duration and audit terms — minted by the provider to the owner (P-CAP-10, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md:459`, § 6.5.7 at `:1262-1274`). So the vocabulary now holds three owner-minted rights and one provider-minted contract; keeping them apart is what keeps storage pooling implementable later without teaching the grant model about disks.
- **`can_discover` stays as it is** — a granter-side trust flag (`packages/backend/src/domain/trust_reducer.rs:23-28`), now documented as policy rather than as a Space right.
- **#308** takes three answer sources: owned → the owner's own nodes only; frozen → the node's serve-list as a receipt-free offer (§ 6); who may ask → `can_discover` plus rate limiting.
- **#212 Q4** cannot be gated by Discover any more; the direction is Fetch.
- **Parked product question, for #308:** whether finding an owned Space through a third-party node _while the owner is offline_ is wanted at all. If it is, a narrow owner-signed Discover returns as a credential the asker presents and the holder only verifies — never as a right the holder enforces on the owner's behalf.
