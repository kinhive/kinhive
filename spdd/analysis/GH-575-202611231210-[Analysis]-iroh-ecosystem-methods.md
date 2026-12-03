# Analysis: Methods worth adapting from the public iroh ecosystem

## Status

- **Decisions answered** on 2026-11-23: D-1 to D-9, each recorded in its own section. Nothing in those records is a card yet.
- **Cards deferred.** Implementation waits until the application is brought in line with `idea/` and the owner's invariants, including the move to a custom protocol on top of iroh. Until that work lands, this analysis is input to that design — not a backlog — and several of its decisions (the base hash in a write, the revocation notice, the isolation of a re-share edge) are protocol-shaped questions that the new protocol will answer outright.
- **Re-validate before cutting any card.** Every `file:line` here is pinned to `f4372ddd`. The protocol rework moves exactly the files the findings cite, so the verdicts — including the "already true" rows — must be re-checked against the new tree rather than trusted.

- **Re-evaluated on 2026-12-03 against `9a49fca5`.** 53 rows: 17 `implemented`, 14 `superseded`, 18 `still-open`, 4 `drop`. Everything built on the re-share edge is superseded by R8 (#604); D-7 is answered by the grant line (P-CAP-26/27); D-8's premise dies with the ciphertext plane. The `still-open` set collapses into eight owners: five are cards cut from this record (#615 throttled provider, #616 push/observe wire tests, #617 collector watchdog, #618 logging docs, #619 seven-day link default) and the rest live in #577, #579, #210, #159 and #504. **The table below is historical — its anchors are pinned to `f4372ddd` and must not be used to plan work.**
- **Correction to D-9 (2026-12-03):** this record asked for a "typed acknowledgement" before purge. That was an over-specification by the author of this analysis, not the owner's decision; the shipped shape — a separate modal with danger styling and an explicit confirm — is the agreed one.

## Business Input

Source: GitHub issue #575. The owner pointed at the iroh community (showcases plus security and usage Q&A) and asked what from it is worth adapting here — methods and approaches, not only libraries. The community's main hub is its Discord, which is not publicly readable and cannot be reached by a bot this project may invite; the first pass therefore mines public sources only: `n0-computer/awesome-iroh`, the GitHub Discussions and issue trackers of `iroh`, `iroh-blobs`, `iroh-gossip` and `iroh-docs`, the documentation site, the project blog and its relay post-mortem, changelogs, Hacker News threads and the Rust subreddits. Research date 2026-11-23. The external research report carried 27 findings and 15 candidate items; after validation 25 rows remain (seven folded into neighbours, two dropped as not re-verifiable, five new rows added from this tree). A row whose quote or date was not re-checked in this session carries `[from research report, not re-verified]`.

Hard limit: Discord-only material — the showcases and Q&A threads that motivated the request — is **not** covered. The report was produced outside this workstream; this document validates it against `HEAD` `f4372ddd76a78d07556ecc0c808e08834d7e27b4`. What the tree already does is in **Already true here** with the refuting line; what the tree contradicts was dropped or narrowed; what two greps could not settle is `unverified`.

## Linked Work Items

- #575 — this analysis; its decision list below was answered by the owner on 2026-11-23, one at a time (see Status).
- #170 — revocation service consolidation (`D-1`).
- #309 — selective sync.
- #390 / #395 — memory bounds and download preflight.
- #355 / #361 — invite lifetime and retention (`F-09`).
- #210 (deferred) relay choice, #400 (closed) relay throttle — `D-4`, `F-33`.
- #504 (deferred) rate limits — `D-5`. #304 — blob requests name no Space (AUTH-031).
- #572 (deferred), #451 (draft) — encryption and capability work behind `D-8`.
- #570 — SPACE-001 overwrite, adjacent to `D-6`. #159 (draft) — metrics, adjacent to `F-34`.

## What the ecosystem converges on

Seven mechanisms recur across independent projects. Five already describe this tree, which is the main result of the validation.

**Gate before transfer.** iroh-blobs moved client access control into provider events (`iroh-blobs#51`, 2025-01-31), with a mode per event type (`iroh-blobs#142`). `iroh-rings` and `ringdrop` deny before any data moves (`F-01`, `F-27`). Our `blob_auth` already intercepts every read mode and disables `push` (`blob_auth.rs:476`). The open hole is the gate's key: a blob request names no Space (AUTH-031, #304).

**Removal and derived authority.** The external research report frames `p2panda`'s "strong removal" as a gap (`F-06`). The tree contradicts that: isolation of an issued re-share edge is a MUST (AUTH-037, AUTH-016). The issuing node already revokes its own edges in the same batch (`revocation_service.rs:210-235`, AUTH-043). The public alternatives are unsolved too: RCAN delegations are not yet revocable (`rcan#26`, `rcan#43`), and docs tickets cannot be revoked short of a new document (`iroh#2823`). This is `D-1`.

**A ticket is a locator, and the locator leaks.** Tickets package dialing information and "can grant ongoing access" (`F-09`), and maintainers say to authorize on the authenticated connection instead (`F-03`). The address part is treated as sensitive: iroh stopped publishing direct IPs (`iroh#4012`), Delta Chat leaves them out of tickets, and `sendme#130` calls a ticket "already sensitive information". Our invite link copies every local IP into unencrypted base32 JSON (`invite_service.rs:161-163`, `F-30`). This is the main new finding, and it feeds `D-3`.

**Per-client budgets.** The relay token-buckets each client, and the iroh-blobs `limit` example caps by endpoint id (`F-24`). Our `Throttle` handler always accepts (`blob_auth.rs:613-615`). Conversely, when we are the throttled party, the downloader parks the provider as broken (`F-33`). This is `D-5`.

**LWW's clock problem.** "Conflicts are resolved by the writer's own timestamp" (`iroh-docs#120`). Lag tracks skew (`iroh-docs#97`), and the store accepts a ten-minute future shift (`F-18`). Our reconciler overwrites the loser silently (`reconciler/mod.rs:12-14`). This is `D-6`.

**GC is a liveness problem first.** Upstream deleted HashSeq children (`iroh-blobs#314`, fixed), and its GC loop stops after one failed run (`iroh-blobs#291`, open). Our reclaim is liveness-first (`blob_reclaim.rs:1-31`) but cannot see the stall (`F-31`).

**Relays are shared and rate-limited.** The public relays are "for development and testing" (`F-16`). Relay-only is available upstream as an endpoint-wide transport choice, but this tree does not use it: `clear_ip_transports` here only rebinds the sockets to `IROH_BIND_PORT` (`startup.rs:152`). This is `D-4`.

## Findings by area

Verdicts: `adopt`, `consider` (depends on a decision), `already true`, `skip`, `unverified`. `(was: …)` marks a verdict the draft had wrong.

### Authorization and sharing models

| id   | Mechanism (what they do)                                                           | Evidence                                                                                                                                                                                               | Our code today                                                                                                                                                                                                          | Verdict                      | Cost and risk                                                      |
| ---- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------ |
| F-01 | Permission gate before the handler, with implicit deny and expiring membership     | github.com/rikettsie/iroh-rings, v0.8.2: "Implicit deny" (date [from research report, not re-verified])                                                                                                | `blob_auth.rs:476` intercepts every read mode; no grant → refused at gate and wire (AUTH-018, `specs/authorization.md:100`); no membership expiry                                                                       | already true                 | Residual: no membership expiry (D-2)                               |
| F-06 | "Strong removal": a removal invalidates everything derived from the removed member | github.com/p2panda/p2panda [from research report, not re-verified]                                                                                                                                     | Isolation is specified: AUTH-037 (`authorization.md:114`), AUTH-016 (`:98`), bound by `revoking_the_upstream_peer_leaves_the_downstream_edge_active`; issuer's edges revoked in-batch (`revocation_service.rs:210-235`) | skip (was: adopt)            | Adopting it reverses a MUST and its bound tests; input to D-1 only |
| F-07 | Signed delegation chains, with tickets as locators                                 | keyhive [from research report, not re-verified]; rcan#26 (2026-08-05): "RCAN delegations should be revokable"; rcan#43 (2026-09-07): "If only one of them is revoked, the other might still be valid." | `edge_projection.rs:5` is one hop deep. P-CAP-13 delegated mint is proposed (`specs/invariants.md:310`), not built.                                                                                                     | consider                     | L; option C of D-1; upstream revocation is still unsolved          |
| F-09 | Tickets package dialing information and can grant ongoing access                   | docs.iroh.computer/concepts/tickets (2025-12-15)                                                                                                                                                       | Single-use claim with no time limit (`domain/ticket_policy/mod.rs:53`). The link has its own deadline (`invite_service.rs:175-178`).                                                                                    | already true (shape differs) | D-2                                                                |
| F-24 | Budget per client or endpoint, not per IP                                          | iroh-blobs `limit.rs` example (v0.94.0, 2025-09-19); relay docs (2026-08-18): per-client token bucket                                                                                                  | `Throttle` always Ok (`blob_auth.rs:613-615`). AUTH-042 (`authorization.md:230`): no inbound rate limit or connection cap. #504 is deferred.                                                                            | consider (was: adopt)        | M; D-5                                                             |

### Identity and naming

| id   | Mechanism (what they do)                                                             | Evidence                                                            | Our code today                                                                                                                                                                                                      | Verdict      | Cost and risk                                                                          |
| ---- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ | -------------------------------------------------------------------------------------- |
| F-03 | Authorize on top of the TLS-authenticated endpoint id; do not rely on ticket secrecy | iroh discussions 3168 (2025-02-05) and 4461 (2026-08-02)            | Gate and write-forward resolve the peer from QUIC/TLS (`blob_auth.rs:500-526`; AUTH-034, `authorization.md:111`). Admission defaults to Open (`lib.rs:97-105`); docs sync has no per-Space gate (AUTH-031, `:101`). | already true | Residual: AUTH-031 (#304); the draft's "tickets are the only admission test" was wrong |
| F-28 | Persist the endpoint key; design so an id can be rotated                             | docs endpoints page (2026-06-09); iroh discussion 4532 (2026-09-14) | Key persisted at `startup.rs:73` with mode 0600 (`:115`). IROH-003/004 (`specs/endpoint-runtime.md:32-33`). Per-Space author (`lifecycle.rs:48-50`).                                                                | already true | Residual: no rotation path                                                             |

### Discovery and addressing

| id   | Mechanism (what they do)                                                                                                     | Evidence                                                                                                                                                                            | Our code today                                                                                                                                                                             | Verdict                  | Cost and risk                                                              |
| ---- | ---------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------ | -------------------------------------------------------------------------- |
| F-29 | Address lookup publishes only the home relay URL; mDNS and DHT are opt-in; confidential rendezvous for third-party discovery | iroh#4012 (2026-03-12); docs dns-address-lookup (2026-06-15): "publishes only the home relay URL, not direct IP addresses"; iroh-lighthouse [from research report, not re-verified] | `presets::N0` (`startup.rs:146`), no lookup override, no mDNS/DHT symbol; providers from our registry (`content_discovery.rs:23`)                                                          | already true (inherited) | None                                                                       |
| F-30 | Keep direct IPs out of shareable tickets                                                                                     | chatmail/core v2.69.0 `peer_channels.rs` (2026-11-09): "Direct IP address is not included as this information can be persisted by email providers."; sendme#130 (2026-06-08)        | **Contradicts the draft's "optional relay URL".** Invite copies every `ip_addrs()` (`invite_service.rs:161-163`, `:183-188`) into unencrypted base32 JSON (`domain/space_invite.rs:14-24`) | adopt                    | S; the redeemer already dials via relay (`invite_service.rs:228-240`); D-3 |

### Transport, NAT and relay policy

| id   | Mechanism (what they do)                                                                          | Evidence                                                                                                                                                                                                                                                      | Our code today                                                                                                          | Verdict               | Cost and risk                                                   |
| ---- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | --------------------- | --------------------------------------------------------------- |
| F-02 | `EndpointHooks` gate dials and handshakes; Router incoming-connection filter                      | iroh#3688 (2025-11-20); iroh blog 0.98 (2026-04-17)                                                                                                                                                                                                           | Absent: no hook or incoming filter in the backend. `ClientConnected` is always accepted (`blob_auth.rs:500-506`).       | consider (was: adopt) | M; substrate for option C of D-3                                |
| F-11 | NAT traversal goes direct most of the time, with relay fallback                                   | docs (2026-03-05): about 9 in 10; blog (2026-06-18): 95–99%                                                                                                                                                                                                   | Default stack (`startup.rs:146`); outcome surfaced at `peer_api.rs:126-141`                                             | already true          | Support/docs only                                               |
| F-12 | Relay-only operation is available in production; direct connections disclose IPs                  | iroh#3637 comment (2025-11-17): "This is now possible, even in production"; configuring-networks (2026-07-30): "No UDP at all: relay connections only."; security-privacy docs (2026-07-21); iroh#2957 comment (2025-02-05): no guarantee an IP is never sent | `clear_ip_transports` only rebinds for `IROH_BIND_PORT` (`startup.rs:152`). The path is observable (`peer_api.rs:126`). | consider              | S–M; D-3. The draft's "not shipped" was wrong (folds old F-13). |
| F-16 | Public relays are for development, rate-limited, and a single home relay is a ~30 s outage window | add-a-relay docs (2026-09-03): "The public relays are for development and testing…"; public relays page (2026-03-05): "Traffic is rate-limited to prevent abuse"; iroh#4319; 443/TLS detail [from research report, not re-verified]                           | `presets::N0` with a single relay set (`startup.rs:146`); #210 deferred                                                 | consider (was: adopt) | D-4 (folds old F-17)                                            |

### Sync semantics and conflict handling

| id   | Mechanism (what they do)                                                                  | Evidence                                                                                                                                             | Our code today                                                                                                                                    | Verdict                       | Cost and risk                                                |
| ---- | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- | ------------------------------------------------------------ |
| F-18 | Writer-stamped LWW: ties broken by hash, a ten-minute future cap, and the loser is silent | iroh-docs#120 (2026-09-09, open): "Conflicts are resolved by the writer's own timestamp"; iroh-docs#97 (2026-05-06); iroh-docs `sync.rs` at v0.100.0 | `reconciler/mod.rs:12-14` "silently overwritten". Four conflict kinds, none writer-vs-writer (`mirror_state/mod.rs:64-73`).                       | consider (was: adopt)         | S–M; D-6                                                     |
| F-19 | Do not let one peer's "missing blob" poison availability; tell absence from failure       | iroh-docs#82, iroh-blobs#360 [from research report, not re-verified]                                                                                 | Absence is classified (`multi_source_download.rs:178`). Falls back to every trusted peer (`:203-216`), with a demoted/parked filter (`:220-236`). | already true (folds old F-20) | Residual: a demoted provider is re-asked only after cooldown |

### Storage lifecycle, dedupe and GC

| id   | Mechanism (what they do)                                                | Evidence                                                                                                                                          | Our code today                                                                                                                                                    | Verdict      | Cost and risk                     |
| ---- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ | --------------------------------- |
| F-21 | Partial downloads lost on hard kill                                     | iroh-blobs#254 (2026-08-18, open)                                                                                                                 | Pinned store behaviour not tested here                                                                                                                            | unverified   | XS check before any spend         |
| F-22 | GC must traverse HashSeq children; GC is opt-in with a protect callback | iroh-blobs#314 (2026-10-23, fixed by iroh-blobs#317); `gc.rs` at v0.104.1                                                                         | Liveness-first, staged only (`blob_reclaim.rs:1-31`); subtracts live doc hashes, tags, temp tags (`:276-317`); gate refuses HashSeq children (`blob_auth.rs:448`) | already true | None                              |
| F-31 | Upstream GC loop stops for good after one failed run                    | iroh-blobs#291 (2026-10-17, open); the pinned `gc.rs` `run_gc` exits its loop after a failed `gc_run_once`                                        | GC is wired at `startup.rs:180-186`. No detection of a stopped loop.                                                                                              | adopt        | S; detect and surface it, no bump |
| F-32 | Blobs not referenced from any doc or tag are collectable                | iroh-docs `api.rs` `drop_doc`: "Content blobs will be deleted through garbage collection unless they are referenced from another document or tag" | SPACE-009 (`specs/space-identity.md:118`): bytes orphaned by any path other than a removal are never reclaimed                                                    | consider     | M; D-5                            |

### Resource limits and abuse

| id   | Mechanism (what they do)                                                                                       | Evidence                                                                                                   | Our code today                                                                                                                                                          | Verdict                | Cost and risk                                            |
| ---- | -------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- | -------------------------------------------------------- |
| F-04 | `push` accepted from any peer (0.94.0–0.103.0); after the fix, `get_many` and `observe` follow their own modes | iroh-blobs#270 (merged 2026-10-02); blog iroh-blobs-push-fix (2026-10-08): "But it can fill up your disk." | Pinned 0.103.1 is the fixed release; mask `blob_auth.rs:476-483`; push rejected `:588-591`; observe gated `:593-610`                                                    | already true           | Residual: no wire test for push or observe refusal       |
| F-25 | Unbounded retry queues and leaked per-peer state                                                               | iroh issue cluster [from research report, not re-verified]                                                 | Bounded ledger (`retry_ledger.rs:16`) and bounded re-dial (`join_service.rs:395-397`)                                                                                   | already true (partial) | Residual: bounds providers, not queued work per provider |
| F-33 | Being throttled is not being broken                                                                            | relay rate limiting (F-16); iroh-blobs `limit.rs` `ERR_LIMIT`                                              | `ERR_LIMIT` → `RateLimited` (`multi_source_download.rs:106-114`), yet `:316-321` records every non-`ProviderError` failure in the ledger, parking a throttling provider | adopt                  | S; residual of #400, no card yet                         |

### Observability and ops

| id   | Mechanism (what they do)                                              | Evidence                                                                                              | Our code today                                                                                                  | Verdict               | Cost and risk      |
| ---- | --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | --------------------- | ------------------ |
| F-26 | Detect operational failure early; n0's relay outage was detected late | blog relay-down-a-post-mortem (2024-11-19); log-growth detail [from research report, not re-verified] | Diagnostics bundle (`diagnostics.rs:59-81`); no metrics (#159 draft)                                            | consider (was: adopt) | S–M                |
| F-34 | Debug iroh with ERROR/WARN first, then the `iroh::_events` target     | iroh discussion 3079 (2025-01-08); iroh DEVELOPMENT.md                                                | `lib.rs:71-78` defaults to `kinhive_backend=info,warn`, so `_events` is off and there is no documented override | adopt                 | S; docs and bundle |

### Sharing UX

| id   | Mechanism (what they do)                                      | Evidence                                                                                                                                                                                                | Our code today                                                                                                                               | Verdict  | Cost and risk |
| ---- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | -------- | ------------- |
| F-27 | Single-use codes, deny before data, receive state, QR tickets | teamtype v0.9.3 (2026-10-28): "The code only works once."; ringdrop v0.22.1 (2026-09-25); tickets docs: "Tickets work well in QR codes"; temp-dir/resume detail [from research report, not re-verified] | Temp file then rename (`sync/apply.rs:1-6`); single-use claim (`ticket_policy/mod.rs:53`); no QR in web (grep); receive state not re-grepped | consider | S; UI only    |

Dropped: `F-15` (CGNAT re-bind) and `F-23` (re-import RSS) could not be re-verified; #390 already tracks RSS. Folded: `F-10` into `F-29`, `F-13` into `F-12`, `F-17` into `F-16`, `F-20` into `F-19`. Skipped as before: `F-08` and `F-14`.

## Already true here

Each item closes a research question. The anchor is the line that refutes the draft.

1. **Post-fix blob mask.** `blob_auth.rs:476-483`, `:588-591`, `:593-610`. No iroh-blobs#270 work is needed. Gap: no wire test for push or observe (W-04).
2. **Deny without a grant.** AUTH-018 (`authorization.md:100`); `tests/blob_auth_security.rs:63`. Gap: authorization is per hash, not per Space (AUTH-031).
3. **One revocation service; issued edges revoked in the same batch.** `revocation_service.rs:29`, `:126`, `:210-235` (AUTH-043). On the issuing node, a revocation closes both the grant and the edges issued to that peer.
4. **Edge isolation is specified, not missing.** AUTH-037 (`authorization.md:114`) and AUTH-016 (`:98`), both with bound tests. `F-06` is a design fork (D-1), not a bug.
5. **Revoked edges survive as records.** `edge_projection.rs:5`.
6. **Absence is not failure.** `multi_source_download.rs:178`, `:203-236`. Gap: `RateLimited` parks the provider (W-02).
7. **Bounded retry state.** `retry_ledger.rs:16`; `join_service.rs:395-397`.
8. **Liveness-first reclaim.** `blob_reclaim.rs:1-31`, `:137`, `:276-317`. The gate refuses HashSeq children (`blob_auth.rs:448`). Gaps: a stalled GC (W-03) and superseded blobs (SPACE-009).
9. **Removal keeps user files.** `lifecycle.rs:268` (SPACE-005). Remaining question: D-9.
10. **Containment, plus temp file and rename.** `sync/safe_root.rs:1-8`, `sync/apply.rs:1-6`. This already covers the "temp dir then move" half of `F-27`.
11. **Path observability.** `peer_api.rs:126-141` (CONNPATH-001..003).
12. **Persistent identity and per-Space author.** `startup.rs:73`, `:115`; `lifecycle.rs:48-50`.
13. **Bounded custom ALPNs.** `reshare_write.rs:32` and `entitlement_claim.rs:49`; IROH-005 (`endpoint-runtime.md:59`).
14. **No IPs in address lookup; no mDNS or DHT.** Inherited from `presets::N0` (`startup.rs:146`). Gap: the invite link re-exposes the IPs (`F-30`).
15. **Disk preflight and selective sync.** `disk_space.rs:1-17` (SYNC-011); `fs/selection.rs:30`.
16. **Single-use claim with its own link deadline.** `ticket_policy/mod.rs:53`; `invite_service.rs:175-178`.

## Decisions

The owner decides these one at a time; each is phrased so that a card can be cut from the answer.

### D-1. Re-share authority: what the protocol enforces, and what good will may add

**Decided (2026-11-23).** Isolation stays — AUTH-037 and AUTH-016 are the rule — and the capability chain is out. A notice channel was already planned as best-effort, so what is left is not "derived edges or not" but **which layer carries which part**, and what a notice may be trusted to do.

**Two layers, and only one of them is enforceable.**

- _Protocol, enforceable locally._ Every node decides for itself and needs nobody's cooperation. The issuer admits a downstream operation only against its own edge table (`protocol/reshare_write.rs:176`, deny-by-default, AUTH-034); the revoking node enforces revocation per request without any signal reaching the revoked peer (AUTH-042). Nothing in this layer waits for a message.
- _Application, best-effort by nature._ That the re-sharer learns it was revoked, marks the edge, stops forwarding and purges its copy. AUTH-042 permits a future notice channel in as many words ("not transmitting it is a property of the current implementation, not a prohibition"), and the enforcement point for a courtesy cascade already exists: the same `write_edge_toward` lookup that refuses an inactive edge. What cannot be built is a _guarantee_: a modified re-sharer keeps serving what it holds, and no notice recalls bytes (SPACE-007 keeps removal local).

**The fork that remains is the notice design**, and three properties decide whether it is worth its surface:

1. **Authentication.** A notice that flips an edge must be signed by the node that issued the upstream grant, bound to (Space, edge, generation), and accepted only where the receiver already holds a trust row toward that node. Without it, any third peer can send "you were revoked" and cut a downstream's access — a cheap denial of service aimed at the re-sharer.
2. **Delivery while the peer is offline.** Best-effort means drop, which only helps when the re-sharer is online at the moment of revocation. Anything stronger needs a mailbox: a new store and a new retention rule.
3. **What the downstream sees.** A cascaded edge dies silently from the downstream's side; a reason code (`ReshareError::UpstreamRevoked`) turns a mystery failure into an explanation for the price of one variant.

**Recorded (2026-11-23).** A stands and C is withdrawn. The cascade is a **policy the re-sharer declares**, not a behaviour the protocol imposes: at the moment it accepts a grant, the node records whether a revocation will cascade to the edges it issues — **cascade by default**, with an opt-in "keep sharing from my own copy" that leaves its downstream edges untouched. The flag lives with the grant on the receiving node, is read when the revocation becomes known (a notice, or the next failed operation), and stays changeable in that Space's settings, so a node that never touches it keeps the default.

The consequences are properties, not defects:

- The same Space can behave differently per branch: one re-sharer cuts its downstream, another keeps serving. The owner sees neither decision and cannot override either.
- "Keep sharing" is not an evasion to close later — it is the honest model of a peer that already holds the bytes; the owner-side copy should say that instead of implying a recall.
- Cascade-by-default is still best-effort: it needs the node to learn of the revocation, which is what W-15 is for. Without a notice it applies at the next failed operation — the "as fast as contact" baseline AUTH-042 already assumes.

**How the cascade executes (decided 2026-11-23).** It closes every grant type the same way, reads included — and it does so without teaching the blob gate about edges. The re-sharer revokes its own downstream grants for that Space through the path that already exists: `revoke_peer_share` per downstream peer (`peer_service.rs:169`), which removes the tickets/entitlements and the matching edges in one batch (AUTH-043) and stops the active read-sync task. Reads then fail because the grant is gone, writes because the edge is gone. No new gate, no new invariant, and no change to `blob_auth`: the cascade reuses revocation, it does not extend admission.

**Rests on:** F-06, F-07; AUTH-016/037/042/043; `protocol/reshare_write.rs:176`; `revocation_service.rs:210`; `specs/authorization.md:230` (AUTH-042); SPACE-007.

**Blocks:** W-15 (notice channel), W-16 (reason code). The draft's derived-edge items stay withdrawn; their assertion already exists as `revoking_the_middle_peer_does_not_cascade_to_third_peer`.

### D-2. Do invites stay claim-bounded, or become reusable locators?

- **A)** Keep today's shape: a single-use claim, no time bound by default, and a separate link deadline. A link is a one-shot.
- **B)** Reusable ticket, with per-peer authorization at the gate (the ecosystem default). Fewer re-invites, but a leaked link stays valid until it is revoked.

**Recommendation: A.** The link already leaks addresses (`F-30`), so it should not also be durable. **Anchors:** `domain/ticket_policy/mod.rs:53`, `invite_service.rs:175-178`. **Blocks:** nothing.

### D-3. Is "an unvetted invitee never learns our IP" a product promise?

**Today.** The promise is broken before any connection: the link carries every local IP (`invite_service.rs:161-163`, `:183-188`). After a claim, direct connection exchanges addresses by design, and iroh does not guarantee an IP is never sent (iroh#2957).

**Options.**

- **A)** No promise; keep embedding IPs. First contact is fastest, and every link holder sees the addresses.
- **B)** Ship node id plus relay URL only, as iroh's address lookup (iroh#4012) and Delta Chat do. The redeemer already dials via relay (`invite_service.rs:228-240`). Cost: S; first contact may start on the relay. Promise: "the link does not reveal your IP".
- **C)** B plus relay-only until the claim succeeds, through an incoming filter or `EndpointHooks` (`F-02`, `F-12`). Promise: "an unvetted invitee never learns your IP". Cost: M, plus relay bandwidth under the public rate limit that already caused #400.

**Recommendation: B, whatever the positioning** — the widest exposure, the cheapest to close. C only if the product promises non-disclosure to strangers. **Rests on:** F-02, F-12, F-29, F-30.

**Recorded (2026-11-23): A.** Invites go to trusted people by design, so the link keeps the direct addresses and no non-disclosure promise is made; B and C are not taken now. The relay-only question is parked as #577, where its endpoint-wide-versus-per-invite shape and the relay's bandwidth cost are the deciding factors.

### D-4. Relay strategy: public preset, self-hosted, or both?

- **A)** Keep `presets::N0` (`startup.rs:146`). Zero ops. The relays are documented for "development and testing", they are rate-limited, and a home-relay loss means roughly 30 s unreachable (iroh#4319).
- **B)** Self-host one relay and keep the public one as a second URL. Costs a service to run; buys an availability story we control.
- **C)** Self-host only. Best metadata story, weakest reachability.

**Recommendation: A while #210 is deferred; B before any availability promise or before option C of D-3.** **Anchors:** `startup.rs:143-152`, `config.rs:94`. **Blocks:** W-07.

**Recorded (2026-11-23): A now; B and C deferred.** Production stays on the public preset. Self-hosting is postponed rather than rejected — it becomes worth doing when a second production host exists, because the TLS certificate and the 443/WebSocket listener are operational work that does not pay for itself on one host; C only if metadata secrecy ever becomes a product promise.

### D-5. Is a per-space or per-peer budget a commitment?

**Today.** No budget: throttle none (`blob_auth.rs:613-615`), no rate limit (AUTH-042), superseded blobs never reclaimed (SPACE-009), #504 deferred.

**Options.**

- **A)** None (today).
- **B)** A per-Space stored-bytes cap at apply time, plus reclaiming superseded blobs.
- **C)** B plus a per-connection served budget in the blob gate, which sees every request.

**Recommendation: B.** Storage is the scarce resource on the target host. Add C only once stranger invites exist. **Rests on:** F-24, F-32, F-33. **Blocks:** W-08, W-09.

**Recorded (2026-11-23): parked.** No cap now. It waits on the frozen-Space implementation — #539 is the design record, not the implementation, and its scope already assumes a holder-set quota ("the holder knows the grant will not expire and sets its own quota"), so a cap designed before that shape exists would have to be guessed twice. The parking issue is #579, blocked by #539. What stays nearer is the disk floor on the write-forward path, which today has no `disk_space` check at all.

### D-6. Conflicts: silent LWW, LWW plus a surfaced flag, or conflict copies?

**Today.** LWW is silent (`reconciler/mod.rs:12-14`); all four `ConflictKind`s are failures to apply (`mirror_state/mod.rs:64-73`); `keep_both` exists only for local-vs-incoming (`conflicts.rs:22`). Upstream, the writer's timestamp decides (iroh-docs#120) and a skewed clock can win for up to ten minutes. #570 is adjacent.

**Options.**

- **A)** Silent LWW. Costs nothing; the loser never learns.
- **B)** LWW plus a surfaced `ConcurrentEdit` kind with both authors and the losing hash. The losing blob already stays in the store (SPACE-009), so recovery needs no new retention. Entries carry no causal link, so detection is heuristic (different author within the skew window). Cost: S–M.
- **C)** Automatic conflict copies via `keep_both`. Nothing lost, but noisy, and a copy syncs unless kept local. Cost: M.

**Recommendation: B, with C left as the explicit user action that already exists.** **Rests on:** F-18. **Blocks:** W-05.

**Recorded (2026-11-23): the earlier declared time wins; the later write is rejected, not merged.** The existing entry keeps the path. An incoming write that loses the comparison is not applied and raises a visible conflict on the writer's node, where that author decides: re-apply on top of the current entry, keep their version as a copy, or discard it. Nothing is overwritten silently and nothing is lost — the losing bytes are already local to the person who wrote them.

**What the rule needs to be correct.** "Earlier declared time wins" only makes sense between _concurrent_ writes. Without a way to tell a next revision from a competing edit, the same author's second edit would also be rejected and a path could be written once and never updated. `ReshareWriteOp` carries `mtime_ms` and no base (`reshare_service.rs:56-68`), so today the receiver cannot tell the two apart. Three ways to give it that knowledge:

- **(a)** Carry the base hash of the entry the writer edited. Exact, makes the conflict message specific ("your base is stale"), and lets the loser retry on the current entry. Protocol field; M.
- **(b)** Same-author heuristic: same author may update, another author is rejected. Cheap, and it misfires the moment two people legitimately collaborate on one file.
- **(c)** Per-path first-author ownership: any other author is always rejected. Simple and predictable, but it freezes collaboration at the path level.

**Recommendation: (a).** It is the only shape where "reject the later write" does not also reject ordinary edits.

**Policy split (2026-11-23).** Binary content — detected from the bytes, not from the extension alone — gets no base and no merge: the first write keeps the path, a later write is rejected and becomes a conflict copy on the losing author's side. Text gets the base hash in the op and a three-way line merge performed by the losing author, sent as an ordinary write when it is clean. Rapid same-author edits never form a queue in the first place: the watcher debounces per path (500 ms, `notify_adapter.rs:102-120`) and forwards current content rather than deltas — the base is needed for the edits that span a network boundary, not for keystrokes.

Finer merge strategies (block-level hashes, format-aware merging, CRDTs) are parked with their triggers in #580.

### D-7. What ends an inactive Space?

**Today.** The supervisor re-dials at 5 s → 60 s with no end (`join_service.rs:395-397`). Proposed P-CAP-26 (dormancy) and P-CAP-15 (lease lapse) both keep the mirrored bytes (`specs/invariants.md:312`, `:323`).

**Options.**

- **A)** Nothing ends it (today).
- **B)** Age out the sync loop after N stalled rounds and surface the Space as "stalled". Files and rows stay.
- **C)** Sweep the rows and pending reclaims after N days without a neighbour.

**Recommendation: B.** The cost that motivates the question is the loop and the resident memory it holds (#390). Retention of the data is the owner's call, not a timer's. **Blocks:** W-10.

**Recorded (2026-11-23): a slow ceiling, a stalled state, and a manual resume.** Re-dialing continues but decelerates far past the current 60 s cap — the floor and the deceleration are configuration, with the shipped default set at roughly one attempt per hour when a Space has been unreachable long enough. The Space is marked `stalled` once the effective delay (backoff plus jitter) passes a configurable threshold, five minutes by default; in that state the UI offers a forced resume, which resets the backoff and starts a round immediately. Data is untouched: files and rows stay, and the forced resume is a user action, not a retention policy.

This also retires most of the churn that motivated the question: session rebuilds only happen for a round that started and stalled, and with the re-dial at an hourly floor there are far fewer rounds to stall. Anchors: `join_service.rs:420-470` (supervisor loop, `NEIGHBOR_REDIAL_MAX`), `:290-300` (timeouts).

### D-8. Are blobs held by a re-sharer encrypted at rest?

**Today.** No: no crypto symbols in the backend; a re-sharer serves plaintext under the owner's gate (AUTH-017). P-CAP-14/23 (ciphertext re-offer, crypto-shredding) are proposed only (`specs/invariants.md:311`, `:320`).

**Options.**

- **A)** Plaintext; disk encryption is the host's concern. Costs nothing. A re-sharer can read everything it relays, and nothing can be shredded.
- **B)** Per-Space content key; blobs stored and served as ciphertext (enables P-CAP-14/23). Cost: L — changes hashes, dedupe, the gate and the apply path.
- **C)** Store-level encryption under a node key. Protects a stolen disk, not a curious re-sharer. Cost: M.

**Recommendation: A, stated in the spec; B only inside #572 with P-CAP.** None of the verified public findings covers encryption at rest. **Blocks:** #572 and any ciphertext re-offer item.

**Recorded (2026-11-23): A.** Disk encryption is the host's concern; kinhive does not spend time on it. P-CAP-14/23 stay proposals: if ciphertext re-offer or crypto-shredding is ever needed, it enters through #572 with a P-CAP rather than as a silent change to the store.

### D-9. Is an unpurged removed Space user-managed or retention-swept?

**Today.** User-managed by construction: `remove_share` needs the open document or returns 404 (`lifecycle.rs:126`), and `release_share_storage` drops it and purges the mirror rows (`:315-341`), so a later purge has nothing to act on (SPACE-005).

**Options.**

- **A)** User-managed; say so at removal and in `specs/space-identity.md`. Cost: S.
- **B)** Retention sweep: keep a manifest at removal and delete the files after N days. Cost: M. It deletes user-visible files on a timer.
- **C)** Keep a manifest so that purge stays available after removal, with no timer. Cost: S–M.

**Recommendation: A**, with a removal-time notice. Choose C only if users ask for a late purge. **Blocks:** W-11.

**Recorded (2026-11-23): forget by default, purge as a guarded opt-in.** Removal keeps today's default — the app forgets the Space and leaves the files on disk — and the confirmation dialog says so plainly instead of implying a clean-up. Purging is an explicit, secondary action behind a destructive confirmation — its own modal with the danger styling and an explicit confirm — because it is the only path that deletes the user's visible files. No manifest and no timer: purge remains a decision taken at removal time, which is the only moment the mirror rows still exist to compute it from.

**Recorded (2026-11-23): single-use, one week, three knobs.** A new invite defaults to `MaxUses { max: 1 }` together with `ExpiresAfter { duration_secs: 604800 }`, and the owner can change three things per invite: the expiry, the number of uses, and whether the link is reusable at all. That is a behaviour change — `default_constraints()` is single-use with **no** time limit today (`ticket_policy/mod.rs:53`), and the API accepts an invite with no expiry at all.

One interaction is not settled here: #355 gives an unredeemed link a lifetime of its own (`link_expires_at`), separate from the access it grants. Until that lands there is a single clock; after it, the week has to be assigned to the link, to the access, or to both.

**Recorded (2026-11-23, target shape).** After #355 the two clocks default to: the link lives seven days, the access lives one year counted from the invite's creation — never shorter than the link, because both start at the same instant. The owner can change both, including switching the access to an open-ended policy. "Open-ended" is a renewal policy, not a token without a window: P-CAP-24 caps every window at twelve months, P-CAP-25 renews the line on any authenticated contact, and P-CAP-26 turns a line `dormant` when contact is lost long enough — dormancy stops use, serving and renewal without revoking anything. One year is therefore exactly the protocol ceiling; asking for "forever" means "renew", not "a longer window". Until #355 lands there is a single clock and the week applies to both, which is the current `expires_at` field.

## Candidate work items

Survivors only. Every work item that a decision gates waits for that decision before a card exists.

| id   | Item                                                                                                                                                                                                       | Rationale                                                                     | Evidence   | Size | Gated by           | Lands at                                                                                         |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ---------- | ---- | ------------------ | ------------------------------------------------------------------------------------------------ |
| W-01 | Omit direct addresses from invite links                                                                                                                                                                    | The link discloses every local IP to whoever sees it                          | F-30, F-12 | S    | parked (D-3 = A)   | `invite_service.rs:161-163`, `domain/space_invite.rs:14-24`                                      |
| W-02 | Do not park a provider on `RateLimited`                                                                                                                                                                    | Throttling is not failure; residual of #400                                   | F-33, F-16 | S    | —                  | `multi_source_download.rs:316-321`                                                               |
| W-03 | Detect a stopped upstream GC loop and surface it                                                                                                                                                           | One GC error stops reclamation silently until restart                         | F-31, F-22 | S    | —                  | `blob_reclaim.rs:82-91`, `startup.rs:180-186`                                                    |
| W-04 | Wire tests for push and observe refusal                                                                                                                                                                    | The mask is right but only get and get_many are wire-tested                   | F-04       | S    | —                  | `tests/blob_auth_security.rs`                                                                    |
| W-05 | Binary paths reject a later write and raise a conflict copy; text carries a base hash and merges three-way at the losing author                                                                            | The loser learns and recovers instead of being overwritten                    | F-18       | M    | D-6                | `mirror_state/mod.rs:64-73`, `services/reshare_service.rs:56-68`, `reconciler/engine.rs:101-105` |
| W-06 | Relay-only until the claim succeeds                                                                                                                                                                        | Only if D-3 picks C                                                           | F-02, F-12 | M    | parked: #577       | `startup.rs:143-152`                                                                             |
| W-07 | Self-hosted relay as a second URL                                                                                                                                                                          | Availability and metadata                                                     | F-16       | S    | deferred (D-4 = A) | `startup.rs:146`, `docs/10-deployment.md`                                                        |
| W-08 | Per-Space stored-bytes cap                                                                                                                                                                                 | A grant is an unbounded storage commitment                                    | F-24       | M    | deferred (#579)    | `share_service/mirror_sync.rs`, `sync/apply.rs`                                                  |
| W-09 | Reclaim superseded blobs                                                                                                                                                                                   | SPACE-009 gap                                                                 | F-32, F-22 | M    | D-5                | `blob_reclaim.rs:137`, `specs/space-identity.md:118`                                             |
| W-10 | Slow re-dial ceiling (default ~1/h), configurable deceleration and floor; `stalled` state past a configurable delay; forced resume resets backoff                                                          | The loop churns and the UI claims it is connecting forever                    | F-25       | S    | D-7                | `join_service.rs:420-470`, web client                                                            |
| W-11 | Removal dialog: state that files stay on disk by default; purge behind a destructive confirmation (red, typed acknowledgement)                                                                             | The current dialog implies a clean-up that does not happen                    | —          | S    | D-9                | `lifecycle.rs:315-341`, web client                                                               |
| W-12 | Support docs and bundle: iroh warnings and the `_events` opt-in                                                                                                                                            | Today they are hidden by default                                              | F-34, F-26 | S    | —                  | `lib.rs:71-78`, `diagnostics.rs:59-81`                                                           |
| W-13 | Receiving state and an invite QR code in the UI                                                                                                                                                            | Perceived reliability; easier hand-off                                        | F-27       | S    | —                  | web client                                                                                       |
| W-18 | Invite defaults: single-use plus a one-week expiry, with expiry, max uses and reusability editable per invite                                                                                              | The API default never expires; the UI default is one hour                     | —          | S    | —                  | `domain/ticket_policy/mod.rs:53`, `api_types.rs:344-387`, web share panel                        |
| W-19 | Extend the disk preflight to the write-forward path                                                                                                                                                        | A member write has no space check at all today                                | F-24       | S    | —                  | `sync/disk_space.rs`, `protocol/reshare_write.rs:176`                                            |
| W-14 | Check partial-fetch durability on the pinned store                                                                                                                                                         | Unverified; do not spend before checking                                      | F-21       | XS   | —                  | `sync/`                                                                                          |
| W-15 | Revocation notice: signed and bound to (Space, edge, generation), accepted only where a trust row exists                                                                                                   | The re-sharer learns before its next contact — best-effort, never a guarantee | F-06       | M    | D-1                | `protocol/`, `revocation_service.rs:210`                                                         |
| W-16 | Cascade execution: on a known upstream revocation, `revoke_peer_share` for every downstream peer of that Space when the per-grant policy says cascade; `ReshareError::UpstreamRevoked` surfaced downstream | Closes reads and writes through one path instead of a second gate             | F-06       | M    | D-1                | `peer_service.rs:169`, `reshare_service.rs:180`, `protocol/reshare_write.rs:176`                 |
| W-17 | UI: the cascade choice at grant acceptance, and owner-side copy that a revocation cannot recall a copy                                                                                                     | Neither side states today what survives a revocation                          | F-06       | S    | D-1                | web client                                                                                       |

Withdrawn from the draft: derived re-share edges as an enforced mechanism (contradicted by AUTH-037; replaced by the best-effort notice in W-15), the capability chain (C, D-1), the revocation reach test (it already exists), the CGNAT and RSS items (not re-verified), the log-size bound (folded into W-12).

## Limits

- **Discord is not covered.** The showcases and the security and usage Q&A that motivated the request live there, and this document cannot see them.
- **Public sources are biased.** They over-represent maintainer positions and failures that somebody filed. Silence about a mechanism is not evidence that it is unused.
- **Anchors drift.** Every `file:line` above is at `f4372ddd76a78d07556ecc0c808e08834d7e27b4`. Re-grep before implementing.
- **Not re-verified:** every cell marked [from research report, not re-verified]; the claim that the web client has no "receiving" state; and the pinned GC loop behaviour, which was read in source, not exercised. `F-21` is open.
- **Version advice is out of scope.** The analysis treats the pinned crates as the base.
