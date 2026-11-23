# Analysis: Methods worth adapting from the public iroh ecosystem

## Business Input

Source: GitHub issue #575. The owner pointed at the iroh community (showcases plus security and
usage Q&A) and asked what from it is worth adapting here — methods and approaches, not only
libraries. The community's main hub is its Discord, which is not publicly readable and cannot be
reached by a bot this project may invite; the first pass therefore mines public sources only:
`n0-computer/awesome-iroh`, the GitHub Discussions and issue trackers of `iroh`, `iroh-blobs`,
`iroh-gossip` and `iroh-docs`, the documentation site, the project blog and its relay post-mortem,
changelogs, Hacker News threads and the Rust subreddits. Research date 2026-11-23; 27 findings
carried into this analysis, each with a public URL and a quoted date.

Two limits are hard and shape everything below. Discord-only material — the showcases and the Q&A
threads that motivated the request — is **not** covered. And the research is general to iroh: it was
produced outside this workstream and says nothing trustworthy about our tree until it is checked
against it. That check is this document. Every finding kept below was grepped against `HEAD`
`f4372ddd`; anything the tree already does is recorded in **Already true here** with the line that
refutes the research, and anything that could not be settled in two greps is marked `unverified`.
Absence of a finding is not evidence the mechanism is unused — public sources over-represent what
maintainers chose to write down and what somebody filed an issue about.

## Linked Work Items

- #575 — this analysis; the decision list below is what the owner answers next, one at a time.
- #170 — revocation service analysis: the grant-removal machinery `D-1` extends.
- #309 — selective sync (`.kinhive-select`): the availability question in `F-19`.
- #390 / #395 — memory bounds and download preflight: the budget rows in `F-23`.
- #355 / #361 — invite lifetime and retention: adjacent to ticket semantics in `F-09`.
- #406 / #436 — free-mirrored-path and selection-tree manifest: the mirror-row work `F-19` touches.

## What the ecosystem converges on

Six mechanisms recur across independent projects, and they recur because each one answers a failure
somebody already paid for.

**Gate before transfer, not after.** `iroh-rings` puts a permission gate in front of the protocol
handler and answers `DENIED` before a byte moves; implicit deny when a resource has no ring. Our
`blob_auth` already works this way at the blob layer (`packages/backend/src/blob_auth.rs:476`), but
the gate is narrow: it authorizes *this request for this hash*, not "this peer may still serve this
Space". The distinction matters exactly where re-share lives.

**Removal must invalidate transitively.** `p2panda-auth`'s "strong removal" is explicit about it: a
removal invalidates the member's *concurrent* actions and everything derived from them, rather than
closing one edge and leaving the derived grants intact. Our re-share edge is an edge-local grant —
`offer_reshare_edge` records who may write through whom, and `revoke_reshare_edge` closes that one
edge — so the authority a re-sharer passed on does not die with the re-sharer's own grant. That is
the single largest gap the research found, and it is a design fork, not a patch (`D-1`).

**A ticket is a locator, not a credential.** Across the ecosystem tickets embed addresses, go stale,
and are meant to be reusable; authority is checked at the protocol boundary on the peer and the
request. Our ticket policy defaults to a single-use claim with no time limit
(`packages/backend/src/domain/ticket_policy/mod.rs:53`), and invite-link lifetime is a separate
concern (#355). That is a different (and defensible) shape, but it means a link and a serving
permission have separate lifetimes; `D-2` decides whether that stays true.

**Per-connection budgets, not per-IP.** Public relays token-bucket each connection because a
source address is shared by a household, a NAT or a university; iroh itself does no per-IP limiting.
Our node has no per-space or per-peer byte budget at all — `rg` for `quota|max_bytes_per` over the
backend returns nothing — so a grant is an unbounded commitment to serve and to store (`D-5`).

**Last-writer-wins has a clock problem with no safe constant.** `iroh-docs#120` states it cleanly:
with writer-stamped LWW plus a future-shift bound, a writer inside the bound keeps a key forever by
re-stamping, while an honest clock correction of the same size locks the author out. Refusal is also
silent, so the user sees a stale value and no reason. Our conflict enum has four kinds
(`packages/backend/src/store/mirror_state/mod.rs:66`) and no writer-vs-writer case (`D-6`).

**GC is a traversal problem before it is a deletion problem.** A root tagged both `Raw` and
`HashSeq` skipped traversal and untagged children were collected — data loss in an upstream store.
Our reclaim path stages hashes at removal and clears them after reclamation
(`packages/backend/src/services/blob_reclaim.rs:137`), which is the same class of code and deserves
the same paranoia.

## Relevant Codebase Surface

| Concept | Location | Current behavior |
| --- | --- | --- |
| Incoming blob authorization | `packages/backend/src/blob_auth.rs:476` | `EventMask` intercepts `connected`, `get`, `get_many`, `observe`; `push` disabled. Per-request decision on (peer, hash). |
| Live-connection revocation | `packages/backend/src/auth.rs:126` | `revoke` removes the peer from the allow-list; open mode logs that revocation leaves live connections up. |
| Grant removal | `packages/backend/src/services/revocation_service.rs:29` | Every revocation path states which grants it removes and which projections it must invalidate. |
| Re-share edge | `packages/backend/src/services/reshare_service.rs:180` | `offer_reshare_edge` records an edge; `revoke_reshare_edge` (`:234`) closes that edge. Write path is its own ALPN, `packages/backend/src/protocol/reshare_write.rs:32`. |
| Edge projection | `packages/backend/src/store/edge_projection.rs:5` | A revoked edge is recorded as an event and never lost; projections are rebuilt from events. |
| Provider discovery | `packages/backend/src/sync/content_discovery.rs:23` | `RegistryDiscovery` answers the downloader with trusted providers from our own registry, not relay/gossip lookup. |
| Provider selection | `packages/backend/src/sync/multi_source_download.rs:203` | Trusted providers filtered by the retry ledger; "peer lacks it" demotes rather than fails. |
| Retry bookkeeping | `packages/backend/src/sync/retry_ledger.rs:1` | Bounded map, cooldown doubling, cap on parked providers. |
| Re-dial backoff | `packages/backend/src/services/join_service.rs:396` | Bounded backoff while a joined Space stays without neighbours. |
| Conflict kinds | `packages/backend/src/store/mirror_state/mod.rs:66` | Four kinds: incoming path blocked, filesystem apply error, content fetch failed, unknown. |
| Selective sync | `packages/backend/src/fs/selection.rs:30` | `.kinhive-select` parsed per mirror root; the file is local-only at the root (`packages/backend/src/sync/name_policy.rs:47`). |
| GC and reclaim | `packages/backend/src/services/blob_reclaim.rs:82` | `GcConfig` from the reclaim service; pending reclaims staged per Space and cleared only after reclamation. |
| Space removal | `packages/backend/src/services/share_service/lifecycle.rs:123` | Removal stages hashes; `purge` additionally deletes files (SPACE-005 keeps user files otherwise). |
| Path containment | `packages/backend/src/sync/safe_root.rs:6` | `openat(O_NOFOLLOW)` walk; a symlink component is refused, not followed. |
| Relay policy signal | `packages/backend/src/handlers/peer_api.rs:126` | Per-peer path classification (relay vs direct) surfaced to the UI. |
| Endpoint construction | `packages/backend/src/startup.rs:136` | Production endpoint uses the `presets::N0` relay and discovery. |

## Findings by area

Verdicts: `adopt` (mechanism worth taking), `consider` (depends on a decision), `already true`,
`skip`, `unverified`.

### Authorization and sharing models

| id | Mechanism (what they do) | Evidence | Our code today | Verdict | Cost and risk |
| --- | --- | --- | --- | --- | --- |
| F-01 | Ring registry + gate: typed permissions per resource, implicit deny, additive union, expiring membership enforced at request time | github.com/rikettsie/iroh-rings (2026-11-23) | `blob_auth.rs:476` gates per (peer, hash); no resource-level membership with expiry | consider | S–M; needs `D-1` to know what a "resource" is here |
| F-06 | "Strong removal": a removal invalidates the removed member's concurrent actions and everything derived from them | github.com/p2panda/p2panda (2026-11-23) | `revocation_service.rs:29` removes named grants; re-share edges are edge-local and not derived | adopt design goal | L with `D-1`; without it the re-share path outlives revocation |
| F-07 | Authority graph of delegation and revocation certificates; audience-bound capability chains; tickets as locators | github.com/inkandswitch/keyhive (2026-11-23) | `edge_projection.rs:5` records edges and revocations as events — the same shape, one hop deep | consider | L; it is the alternative arm of `D-1` |
| F-09 | Tickets are reusable locators; EndpointId is cached and looked up at runtime; publish carries only the relay URL | docs.iroh.computer/concepts/tickets (2026-11-23) | Ticket policy defaults to single-use with no time limit (`domain/ticket_policy/mod.rs:53`); `share_invite` carries an optional relay URL | already true (shape differs) | `D-2` decides whether single-use stays |
| F-24 | Budget per connection rather than per IP; a public relay token-buckets every connection | docs.iroh.computer + maintainer thread (2026-11-23) | No per-space or per-peer byte budget (`rg quota` → empty) | adopt | M; `D-5` |

### Identity and naming

| id | Mechanism (what they do) | Evidence | Our code today | Verdict | Cost and risk |
| --- | --- | --- | --- | --- | --- |
| F-03 | Public keys are learnable (relays see endpoint ids, any dialer learns the server key); recommend an authorization layer on top, not secrecy of the key | iroh.computer/blog + docs security page (2026-11-23) | `SpaceId` is the owner key; tickets are the only admission test | consider | Design input for `D-1`/`D-3`; no standalone change |
| F-10 | Confidential-topic rendezvous: topic key derived from a shared secret, signed announcements, clamped TTLs, server sees only a derived public key | github.com/Jezza/iroh-lighthouse (2026-11-23) | `content_discovery.rs:23` resolves providers from our own registry — no third party sees the space | already true (different mechanism) | None now; relevant only if discovery ever leaves the node |

### Transport, NAT and relay policy

| id | Mechanism (what they do) | Evidence | Our code today | Verdict | Cost and risk |
| --- | --- | --- | --- | --- | --- |
| F-02 | `EndpointHooks`: `before_connect` gates outgoing connections pre-packet; `after_handshake` sees remote id + ALPN and can reject with code and reason; hooks cannot dial | docs.iroh.computer/connecting/endpoint-hooks (2026-11-23) | `blob_auth.rs:476` gates `connected` at the blob layer; no outgoing dial gate | adopt | M; the substrate for `D-3`, and a trap: holding an Endpoint in a hook blocks shutdown |
| F-11 | Deterministic NAT traversal: if a pair works once it keeps working; ~9/10 attempts go direct; relay introduces and falls back | docs.iroh.computer/concepts/nat-traversal (2026-11-23) | `startup.rs:136` relies on the default stack; `peer_api.rs:126` surfaces the outcome | already true | Support/docs only |
| F-12 | "Relay for coordination only" is a recurring request that is not shipped; the shipped lever is app-level path inspection plus reject | iroh issues/threads (2026-11-23) | `peer_api.rs:126` classifies a peer's path; no policy that refuses payload over relay | consider | S–M; a product promise first (`D-3`) |
| F-13 | Relay sees identities, IPs, timing and volume, never content; direct connections exchange peer IPs | docs.iroh.computer/concepts/security-privacy (2026-11-23) | Invitee and provider learn each other's addresses during hole punching | consider | Zero code; it is a statement we either make or do not (`D-3`) |
| F-15 | CGNAT mapping lifetime (~50–75 s) re-binds the external tuple mid-transfer; the path drops and re-punches via relay (~26 s) | github.com/n0-computer/iroh/issues/4424 (2026-11-23) | No handling; a long transfer either rides it out or fails into the ordinary retry path | adopt (operational) | S: expect a relay window in long transfers; do not "fix" with keep-alives |
| F-16 | The accept side persists only to its home relay; when that relay dies the endpoint is unreachable ~30 s even if dialers supply another URL | github.com/n0-computer/iroh/issues/4319 (2026-11-23) | Production uses the public relay preset, single relay | adopt | `D-4`; self-hosting or a second URL changes the availability story |
| F-17 | Relay connection is HTTPS→WebSocket on 443; direct connections use OS ephemeral ports, so scoping UDP to 443 buys nothing; self-hosted relay needs a TLS cert | docs.iroh.computer/configuring-networks (2026-11-23) | Deployment docs assume the public relay | adopt (docs) | S: corrects a plausible-sounding firewall advice |

### Sync semantics and conflict handling

| id | Mechanism (what they do) | Evidence | Our code today | Verdict | Cost and risk |
| --- | --- | --- | --- | --- | --- |
| F-18 | Writer-stamped LWW + future-shift bound has no safe constant; refusal is silent, so the loser never learns | github.com/n0-computer/iroh-docs/issues/120 (2026-11-23) | `mirror_state/mod.rs:66` has four conflict kinds, none writer-vs-writer; LWW resolves silently | adopt | M; `D-6` picks the shape (flag, copies, or per-entry token) |
| F-19 | A peer that synced keys but lacks blobs poisons availability: sync never retries those hashes from other peers; a sweep over the whole store fixes reachability | github.com/n0-computer/iroh-docs/issues/82 (2026-11-23) | `multi_source_download.rs:203` demotes a provider that says "lacks it", so the next provider is tried; no sweep | already true (partial) | Residual: a demoted provider is not re-queried after it gains the blob — bounded by the ledger's cooldown |

### Storage lifecycle, dedupe and GC

| id | Mechanism (what they do) | Evidence | Our code today | Verdict | Cost and risk |
| --- | --- | --- | --- | --- | --- |
| F-20 | A missing blob on a provider collapses into the same internal error as a genuine failure, so a scheduler cannot tell "peer lacks it" from "peer broke" | github.com/n0-computer/iroh-blobs/issues/360 (2026-11-23) | `multi_source_download.rs:178` classifies the absence separately and demotes instead of parking | already true | None |
| F-21 | Partial-fetch state is only visible when a fetch ends: a killed process leaves verified bytes but `NotFound`; 27 MiB partial → 192 MiB re-fetch | iroh-blobs issue + changelog (2026-11-23) | Nothing special; we inherit whatever the pinned store does | unverified | Check the pinned behavior before spending anything here |
| F-22 | GC correctness: dual-tag root skipped traversal and untagged children were collected; mark/protect races; writes during GC needed protection | iroh-blobs GC cluster (2026-11-23) | `blob_reclaim.rs:137` stages hashes and clears after reclamation; `lifecycle.rs:123` stages on removal | already true (shape) | Residual: a staged reclaim that never completes is not alarmed (`D-7` adjacent) |
| F-23 | Re-importing present blobs was not O(1): RSS grew linearly, a production node hit 12.8 GB; small-blob workloads amplify it | github.com/n0-computer/iroh-blobs/issues/266 (2026-11-23) | Budget is 512 MB–1 GB; import paths are not instrumented | adopt | M; make import RSS a measured budget line, not a hope |

### Resource limits and abuse

| id | Mechanism (what they do) | Evidence | Our code today | Verdict | Cost and risk |
| --- | --- | --- | --- | --- | --- |
| F-04 | Event-mask bug (0.94.0–0.103.0) let a default provider accept `push` from any connectable peer; fixed in 0.103.1, and after the fix `get_many`/`observe` follow their own modes | iroh.computer/blog/iroh-blobs-push-fix (2026-11-23) | Pinned **0.103.1** (fixed). Mask sets `get`/`get_many`/`observe` intercept, `push` disabled — `blob_auth.rs:476` | already true | None; the mask is already the post-fix shape |
| F-25 | Unbounded-growth failures share a shape: a retry queue re-queued ~×C per 333 ms with no dedup or cap (24 GB), a gossip map leaked one connection per churned peer | iroh issue cluster (2026-11-23) | `retry_ledger.rs:16` caps parked providers; `join_service.rs:396` bounds re-dial backoff | already true (partial) | Residual: the ledger bounds providers, not queued work per provider |

### Operations and UX

| id | Mechanism (what they do) | Evidence | Our code today | Verdict | Cost and risk |
| --- | --- | --- | --- | --- | --- |
| F-26 | The one serious n0 outage was not a protocol failure: unbounded log growth cascaded into a disk failure with ~12 h to detection | iroh.computer/blog/relay-down-a-post-mortem (2026-11-23) | Logs are plain tracing output; no size bound or rotation alarm in the app | adopt | S–M; a bound plus one alarm beats a post-mortem |
| F-27 | Receive UX: write into a hidden temp dir, move into place on completion, resume verified chunks, closed-by-default networks with single-use invite codes | rayfish / ringdrop / teamtype (2026-11-23) | `sync/apply.rs` writes through `SafeRoot`; no visible "receiving" state | consider | S; a UI-facing improvement, not a protocol change |

Skipped: `F-08` (using the ALPN string as a secret — maintainers say authenticate inside the
protocol; we already do), `F-14` (randomized port spraying for symmetric NAT — deliberately not
done upstream, and not a promise we can make).

## Already true here

These rows are the reason this analysis exists. Each one is a research item the tree already
answers; the anchor is what closes it.

1. **Per-request blob authorization with the post-fix mask** — `blob_auth.rs:476`. `get`,
   `get_many` and `observe` are `Intercept`, `push` is `Disabled`, `connected` is `Intercept`. The
   0.103.1 advisory's "a gate on `get` alone is bypassed" does not apply: all three read modes are
   gated.
2. **A revocation path that names its grants** — `revocation_service.rs:29`, with callers in
   `peer_service.rs:98`, `share_service/lifecycle.rs:220` and `handlers/tickets.rs:65`. The
   mechanism the research recommends (state what a revocation removes and which projections must
   follow) is already the file's contract.
3. **Revoked edges survive as records** — `edge_projection.rs:5`. The research's "capability chains
   keep an auditable history" is true here for one hop.
4. **Provider absence is not a failure** — `multi_source_download.rs:178`, `retry_ledger.rs:1`.
   The upstream complaint (`iroh-blobs#360`) is answered by our own classification layer.
5. **Bounded retry state** — `retry_ledger.rs:16` caps the map; `join_service.rs:396` caps re-dial
   backoff. The "unbounded retry queue" family is not open here at the provider level.
6. **Reclaim is staged, not fire-and-forget** — `blob_reclaim.rs:137` clears pending rows only
   after reclamation, and `mirror_state` keeps them across a reload.
7. **Removal without purge leaves user files alone** — `share_service/lifecycle.rs:268`
   (SPACE-005), which is the safer half of upstream's "GC deletes children" failure.
8. **Symlink-hostile writes** — `sync/safe_root.rs:6`: `openat(O_NOFOLLOW)` refuses a symlink
   component instead of resolving it.
9. **Relay path is observable** — `peer_api.rs:126` classifies each peer's current path, which is
   the lever the research says exists for "relay for coordination only".

## Decisions

The owner decides these one at a time; each is phrased so that a card can be cut from the answer.
`Recommendation` marks the mechanism this analysis would take, not a preference.

### D-1. Is a re-share grant derived from the re-sharer's own grant, or an independent edge?

Today `offer_reshare_edge` (`reshare_service.rs:180`) records an edge authorized on its own terms;
revoking the re-sharer closes their grants but not the edge they handed on.

- **A)** Keep edge-local authority; add a per-edge expiry and an explicit "revoke subtree" action on
  the owner's side. Cheap, no protocol change, leaves a window where a revoked peer's grantee still
  serves until the owner acts.
- **B)** Derive edges: an edge is valid only while the grant that created it is valid, and a removal
  invalidates the subtree (p2panda "strong removal"). Needs a derivation link on the edge and a
  reducer rule; changes `edge_projection` and every revocation test.
- **C)** Capability chain per edge (keyhive/UCAN shape): signed delegation with audience and caveats,
  verified on presentation. Largest change; buys offline verification and auditability we do not
  need yet.

`Recommendation:` **B**, scoped to the re-share path only — it answers the actual hole (authority
outliving its source) without adopting a general capability system. Anchors: `reshare_service.rs:180`,
`revocation_service.rs:29`, `edge_projection.rs:5`.
Blocks: W-01, W-02. Does not block the rest.

### D-2. Do invites stay claim-bounded, or become reusable locators with a separate admission test?

- **A)** Today: a single-use claim, no time bound by default. Predictable abuse surface; a link is
a one-shot.
- **B)** Reusable ticket + per-peer authorization at the gate (the ecosystem default). Fewer
  support cases, but a leaked link is permanent until revoked.

`Recommendation:` **A** stays — a house-sharing app benefits more from link hygiene than from
ticket reuse; the cost is that a re-invite is needed after a claim, which the UI should say.
Anchors: `domain/ticket_policy/cedar.rs`, `invite_service.rs:162`.
Blocks: nothing; it only closes a question the research raised.

### D-3. Is "an unvetted invitee never learns our IP" a product promise?

- **A)** No promise. Direct-first; the invitee learns the node's addresses during hole punching
  (`security-privacy` doc). Zero work.
- **B)** Promise for the first contact only: `after_handshake` rejects a non-invited peer, and an
  invitee is served relay-only until the owner accepts (`F-02`, `F-12`). Needs an outgoing dial
  gate and a relay-only policy path; costs relay bandwidth.
- **C)** Promise always: relay-only for everyone. Simplest to state, worst to run.

`Recommendation:` **B** if the product is aimed at people who share with strangers; **A** if the
audience is a household. That is a positioning call, not an engineering one.
Anchors: `auth.rs:126`, `blob_auth.rs:476`, `peer_api.rs:126`.
Blocks: W-03.

### D-4. Relay strategy: public preset, self-hosted, or both?

- **A)** Keep `presets::N0` (`startup.rs:136`). Zero ops; a relay outage is a ~30 s stall per peer
  (`iroh#4319`), and the relay sees our traffic metadata.
- **B)** Self-host one relay (needs a TLS cert and 443/WebSocket — `configuring-networks`), keep the
  public one as a second URL. Costs a service to run; buys an availability story we control.
- **C)** Self-host only. Cheapest metadata story, worst reachability for peers behind a relay-hostile
  network.

`Recommendation:` **B** once there is a second production host; **A** until then.
Anchors: `startup.rs:136`, `config.rs:94`.
Blocks: W-04 (deployment), not the code items.

### D-5. Is a per-space or per-peer budget a commitment?

- **A)** None (today). `rg quota` over the backend is empty. A grant is unbounded in bytes served
  and stored.
- **B)** Per-space stored-bytes cap enforced at apply time; served-bytes left unbounded.
- **C)** Per-space cap plus a per-connection served budget in the blob gate
  (`blob_auth.rs:476` already sees every request, so the counter has a natural home).

`Recommendation:` **B** first (storage is the scarce resource on the target host), **C** when a
public relay or a stranger-invite flow exists.
Anchors: `blob_auth.rs:476`, `blob_reclaim.rs:82`.
Blocks: W-05.

### D-6. Conflicts: silent LWW plus a surfaced flag, conflict copies, or writer-vs-writer detection?

- **A)** Today: silent LWW, four conflict kinds that all describe a *failure to apply*, none that
  describes *two writers* (`mirror_state/mod.rs:66`).
- **B)** Keep LWW, add a `ConcurrentEdit` kind carrying both authors and the losing value, surfaced
  in the UI. Small; the loser still loses the bytes but learns.
- **C)** Conflict copies (`file (conflict from peer).ext`). Safe, noisy, and it changes the manifest
  shape.
- **D)** Per-entry edit token (compare-and-set) so a second writer's write is refused rather than
  overwritten. Correct, but needs a round trip the current apply path does not have.

`Recommendation:` **B**, then **D** only if multi-writer Spaces become real.
Anchors: `mirror_state/mod.rs:66`, `services/share_service/conflicts.rs:15`.
Blocks: W-06.

### D-7. What ends an inactive Space?

- **A)** Nothing (today): a joined Space that stays without neighbours keeps its backoff loop and
  its rows until the owner removes it.
- **B)** Age out the *sync loop* after a bounded number of stalled rounds, keep the Space and its
  files, surface it as "stalled".
- **C)** Sweep the Space itself (rows + pending reclaims) after N days without a neighbour.

`Recommendation:` **B** — the cost that motivated the question is the retry loop and the RSS climb,
not the disk rows. Retention of the data is the owner's call, not a timer's.
Anchors: `join_service.rs:396`, `blob_reclaim.rs:137`.
Blocks: W-07.

## Candidate work items

Only survivors; each needs the listed decision (if any) before a card exists.

| id | Item | Rationale | Evidence | Size | Gated by | Lands at |
| --- | --- | --- | --- | --- | --- | --- |
| W-01 | Derive re-share edges from their source grant; invalidate the subtree on removal | Authority currently outlives its source | F-06, F-07 | M | D-1 | `reshare_service.rs:180`, `edge_projection.rs:5` |
| W-02 | Revocation reach: assert that a revoked re-sharer's grantee stops being served, on all four gates | The hole is stated (see D-1) but untested | F-06 | S | D-1 | `services/revocation_service.rs:29` |
| W-03 | Outgoing dial gate + relay-only mode for an unaccepted invitee | Only if D-3 is a promise | F-02, F-12 | M | D-3 | `startup.rs:136`, new hook module |
| W-04 | Deployment: self-host relay as a second URL, document the port/TLS reality | Availability and metadata | F-16, F-17 | S | D-4 | `infra/`, `docs/10-deployment.md` |
| W-05 | Per-space stored-bytes cap | A grant is an unbounded storage commitment | F-24, F-04 | M | D-5 | `services/share_service/mirror_sync.rs`, `sync/apply.rs` |
| W-06 | `ConcurrentEdit` conflict kind with both authors | The loser currently learns nothing | F-18 | S | D-6 | `store/mirror_state/mod.rs:66` |
| W-07 | Bounded stalled-round counter for a Space with no neighbours | Retry loop outlives its usefulness | F-25 | S | D-7 | `join_service.rs:396` |
| W-08 | Log-size bound plus one alarm on growth | The one real n0 outage was logs | F-26 | S | — | `startup.rs`, deploy config |
| W-09 | Instrument blob import/apply RSS against the 512 MB budget | Re-import growth is a known upstream failure | F-23 | S–M | — | `services/blob_reclaim.rs`, metrics |
| W-10 | Record the CGNAT relay window in the transfer docs and UI copy | Users will see it; better as a known behaviour | F-15 | XS | — | `docs/`, transfer UI |
| W-11 | Receiving state in the UI (apply already writes a temp file plus rename — `sync/apply.rs:5`) | Perceived reliability | F-27 | S | — | web client |
| W-12 | Re-check partial-fetch durability on the pinned store, then decide | Unverified; do not spend before checking | F-21 | XS | — | `sync/` |

Not carried: F-08, F-14 (skip), F-10 (already true, different mechanism), F-03 (input to D-1/D-3,
no work item of its own).

## Limits

- **Discord is not covered.** Showcases and the security/usage Q&A that motivated the request live
  there; this document cannot see them. A later pass needs either an admin-invited bot or an export
  the owner runs himself.
- **Public sources are biased.** They over-represent maintainer positions and failures somebody
  bothered to file. Silence about a mechanism is not evidence it is unused.
- **Anchors drift.** Every `file:line` above is `f4372ddd`. Re-grep before implementing; a moved
  line is not a moved rule.
- **One row is unverified** (`F-21`): the pinned store's partial-fetch behaviour was not tested here.
- **Version advice is out of scope by design.** The analysis treats 0.103.1 as the pinned base and
  recommends no bumps; `F-04` is listed only to close the question, because the tree already carries
  the fixed shape.
