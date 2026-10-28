# Analysis (redesign): Story 79 as a Special Case of the Revocable Write Model

GGQPA-XXX-202610251439; Stage 2D6 (Story 79 model redesign).

Inputs, all staged in `<data-dir>/cache/scratch/spdd-staging/`:

- `GGQPA-XXX-202610251130-[Analysis]-transitive-reshare-privacy.md` — candidate
  comparison incl. Candidate D (B-owned namespace), owner's binding decisions
  1–5, corrected upward-propagation rule.
- `GGQPA-XXX-202610251423-[Analysis]-native-blobs-revocable-auth.md` — native
  iroh-blobs performance + revocable write authorization (variant W1), design
  decisions D1–D4.
- `GGQPA-XXX-202610251130-[Feat]-transitive-reshare-privacy.md` +
  `specs-authorization-proposed.md`/`.patch` — REASONS Canvas and proposed spec.
- `[User-story-79]transitive-reshare-write-forward.md` — the story this redesign
  must express as a special case.

Purpose: merge the two analyses into ONE model where Story 79 (C→B write-forward,
upward travel gated by B→A) is not a bespoke mechanism but the transitive
instance of a general write-operation model, and ground every claim in real code.

Staging only — no repo commit, no push. All artifacts in English.

## §1 Verified code facts (main checkout `<data-dir>/home/kinhive` @ 3958b54)

Every claim below was grepped/read in the working tree this run. Line numbers are
against 3958b54; where a staged analysis cited a different tree, the drift is
noted so downstream stories quote the right lines.

- V1 **iroh `Write` = namespace-secret possession.** `Capability::secret_key()`
  returns `Err(ReadOnly)` for `Capability::Read`
  (`iroh-docs-0.99.1/src/sync.rs:205-208`); `Replica::insert` requires the secret
  (`sync.rs:397 let secret = self.secret_key()?;`), `InsertError::ReadOnly`
  (`sync.rs:664-665`) and its pinned test (`sync.rs:2185`). Cargo pins
  `iroh-docs = "0.99.0"` (`packages/backend/Cargo.toml:19`); verified on the
  0.99.1 source in the registry. Consequence: any Write grantee of a namespace
  holds that namespace's secret — revocation needs namespace rotation.
- V2 **The only production ticket mint is Read.** `create_invite` calls
  `issue_ticket(state, space_id, "Read", …)`
  (`services/invite_service.rs:41`); `redeem_invite` rebuilds a `DocTicket` with
  `Capability::Read(namespace_id)` and `source_nodes = [issuer]`
  (`invite_service.rs:120-123`). `issue_ticket` maps `"Write"` to
  `iroh_docs::ShareMode::Write` and mints via `doc.share(share_mode, …)`
  (`services/share_service.rs:1090-1131`, mapping at 1115-1117) — that call is
  the secret export.
- V3 **Joiner capability = the ticket's iroh capability.**
  `join_pipeline::import_and_start_sync` matches `ticket.capability` →
  `ShareCapability::Write | Read` (`handlers/join_pipeline.rs:253-255`).
- V4 **Revocable, deny-by-default authorization already exists for blob
  reads.** `create_blob_auth_sender` wires an `EventSender` with
  `ConnectMode::Intercept`, `get`/`get_many: RequestMode::Intercept`,
  `push: Disabled`, `ObserveMode::Intercept` (`blob_auth.rs:362-372`) and answers
  denials with `AbortReason::Permission` (`blob_auth.rs:422, 451, 457, 476`).
  `authorize_blob_access` (`blob_auth.rs:321-354`): internal allow-list
  (empty in production, `blob_auth.rs:254-263`) → `shares_for_hash` → empty =
  `DenyUnknownHash` → `projected_peer_grants_for_node` → grant in any referencing
  share = `Allow`, else `DenyNoGrant`. Wired via
  `BlobsProtocol::new(&blobs_store, Some(blob_event_sender))`
  (`lib.rs:468-479`). Denial is evaluated per request against current projected
  grants, so `GrantRevoked` takes effect immediately at the protocol boundary.
- V5 **Blob auth is per-hash, not per (space, hash).** `authorize_blob_access`
  allows when the peer holds a grant for ANY share referencing the hash
  (`blob_auth.rs:330-351`): the same content registered in two shares is
  fetchable by a grantee of either. Confirms F4 of the native-blobs analysis.
- V6 **New content must be registered before it is fetchable.**
  `watcher::ingest_file` does `doc.set_bytes(ctx.author, …)` for `file:` and
  `meta:file:` keys and then `blob_share_index.register_batch(&[file_hash,
meta_hash], ctx.share_id)` (`fs/watcher.rs:235-274`, registration at 273).
  An unregistered hash hits `DenyUnknownHash` (`blob_auth.rs:332-334`). The
  registration-before-fetch ordering is therefore load-bearing for ANY write
  path, not just the watcher's.
- V7 **Content fetching is already app-mediated, multi-provider and
  hash-addressed.** `get_bytes_multi_source` (`sync/multi_source_download.rs:26`)
  tries local `state.blobs.get_bytes(hash)` first (line 34) → `providers_for` →
  `filter_trusted_providers` (line 85, requires `can_sync_from`) →
  `race_providers` (line 139) with `iroh_blobs::protocol::GetRequest::blob(hash)`
  and `remote.execute_get(conn, request)` (lines 247-249). Local reads reuse the
  same hash (`services/share_service.rs:50, 92, 1454`) — byte-level dedup across
  shares is a property of `FsStore::get_bytes(hash)` and needs no secret.
- V8 **content-announce carries no third-party identity.** Payload is
  `{space_id, content_hashes}` (`protocol/content_announce.rs:27-29`),
  `CONTENT_ANNOUNCE_ALPN = b"/kinhive/content-announce/1"` (line 20),
  256 KB payload cap (line 21); announce targets gated by `can_announce_to`
  (lines 135-143).
- V9 **Revocation enforcement machinery exists.** `revoke_peer`
  (`services/peer_service.rs:36`; `PeerEvent::GrantRevoked` 79,
  `TrustEvent::SpaceTrustRevoked` 88, `AllGrantsRevoked` 108), per-share
  `revoke_peer_share` (159), `enforce_authorization_once` (277) re-evaluating
  Cedar per claimed entitlement (`policy_engine.evaluate_entitlement_validity`,
  line 313) and the periodic loop
  `peer_service::start_authorization_enforcement_loop` driven by
  `config.auth_enforcement_interval` (`lib.rs:591-593`, `config.rs:44`).
- V10 **Pre-cycle Cedar check exists.** `is_share_still_authorized`
  (`share_service.rs:558-572`, 30 s cache) is called at the top of each
  read-sync cycle (call site ≈678) and self-stops the loop on denial;
  `evaluate_share_authorization` uses
  `policy_engine.evaluate_entitlement_validity`
  (`share_service.rs:615`; engine at `domain/ticket_policy.rs:284`).
  Line drift: the native-blobs analysis cited `share_service.rs:678` for the
  function — 558 is the definition, 678 the call site.
- V11 **Namespace entries are signed by a per-space author, not the original
  writer.** `resolve_space_author` (`share_service.rs:888-901`, from
  `space_authors` via `MirrorStateStore`) is the author passed to
  `doc.set_bytes(ctx.author, …)` (`fs/watcher.rs:25-33, 238, 257`). Upstream
  republish privacy (Story 79 rule 1) is therefore already the natural outcome
  of the publish path.
- V12 **Conflict machinery exists.** `ConflictKind`
  (`store/mirror_state.rs:44`), `record_conflict` (`mirror_state.rs:355`),
  `resolve_conflict` (`share_service.rs:1335-1339`), filesystem apply via
  `sync/apply.rs::apply_batch` (73) used from `share_service.rs:424`.
- V13 **A new protocol is one `.accept()` line.** The router already accepts
  `BLOBS_ALPN` (with the auth sender), `GOSSIP_ALPN`, `DOCS_ALPN`,
  `ENTITLEMENT_CLAIM_ALPN`, `TRUST_ANNOUNCE_ALPN`, `CONTENT_ANNOUNCE_ALPN`
  (`lib.rs:477-497`). The pre-write decision point belongs exactly there.
- V14 **Correction to the native-blobs analysis F5.** Its `DownloadPolicy`
  claim (`store.rs:64-75`, auto-download limited to `file:`, "unused") could NOT
  be verified: no `DownloadPolicy`/`auto_download` symbol exists anywhere under
  `packages/backend/src/` in this tree (and `store.rs` does not exist — the
  store module is `store/mod.rs`). Treat as absent-from-this-tree (possibly
  from another branch), not as a fact.

## §2 The unified model: writes as revocable operations

Four layers. Only layer 2 and 3 are new; layers 1 and 4 are the verified existing
surface (V4, V7, V9, V10).

1. **Content layer (unchanged).** Bytes live only in iroh-blobs, addressed by
   hash in `FsStore`. Ops never carry bytes, only `content_hash`. Dedup across
   spaces is free (V7). Publication order is the watcher's proven recipe (V6):
   `doc.set_bytes` → `BlobShareIndex.register_batch` → announce to
   `can_announce_to` targets (V8).
2. **Operation layer (new).** A write is an operation
   `WriteOp {space_id, rel_path, op: create|update|delete, content_hash?, meta}`
   sent to the space's **write-domain owner** — the node holding that namespace's
   secret (owner A for a root space, re-sharer B for a child space minted at B).
   The owner applies it through the existing mirror path
   (`sync/apply.rs::apply_batch` + `record_conflict`, V12) and publishes it under
   the per-space author (V11).
3. **Write-edge layer (new).** Authorization is an event-store edge
   `PeerEvent::GrantCreated {capability: Write}` / `GrantRevoked` per
   (node, space) — the same event family already used for peer grants
   (`domain/peer_reducer.rs:32-41`). Evaluation is deny-by-default and
   deadline-aware via the existing Cedar engine (`evaluate_entitlement_validity`,
   V10). This replaces, over time, `issue_ticket(.., "Write")` = secret export
   (V2).
4. **Enforcement layer (existing, extended).** E1 the write-ops ALPN handler
   denies before anything is written to disk (a second `.accept()` beside
   content-announce, V13); E2 `blob_auth::authorize_blob_access` gates content
   fetch for op payloads and a write op referencing an unregistered hash is
   rejected (V6); E3 pre-cycle `is_share_still_authorized`; E4
   `enforce_authorization_once` + the `auth_enforcement_interval` loop (V9, V10).

Key property (why the edge beats the secret): a secret is a standalone
capability — once leaked it cannot be taken back (V1). An op is a request the
convergence node may reject; the sender's identity comes from the QUIC/TLS
endpoint (`specs/authorization.md` § "Peer Identity via TLS"), and revocation is
an event that changes the decision on the very next op.

### Content path

```mermaid
flowchart LR
  W[writer node] -->|1 doc.set_bytes per-space author| BLOBS[iroh-blobs FsStore by hash]
  W -->|2 register_batch space hash| IDX[BlobShareIndex]
  W -->|3 content-announce hashes only| T[can_announce_to peers]
  T -->|register providers| CPR[ContentProviderRegistry]
  R[reader node] -->|get_bytes hash local first| BLOBS
  R -->|GetRequest blob + execute_get race| PR[trusted providers]
  PR -->|blob content by hash| R
  IDX -.->|DenyUnknownHash if unregistered| R
```

### Write-operation and authorization path (W1)

```mermaid
flowchart TD
  C[grantee C holds write edge] -->|WriteOp rel_path content_hash meta| ALPN[write-ops ALPN handler]
  ALPN --> CHK{E1 write edge active?}
  CHK -->|no| DENY[AbortReason Permission - deny-by-default]
  CHK -->|yes| META{content hash registered in BlobShareIndex?}
  META -->|no| DENY2[reject op - E2]
  META -->|yes| FETCH[get_bytes_multi_source dedup by hash]
  FETCH --> APPLY[apply_batch + record_conflict]
  APPLY --> PUB[doc.set_bytes per-space author + register_batch]
  CHK -.->|Cedar deadline-aware| EVT[event store GrantCreated Write]
```

### Revocation path

```mermaid
flowchart TD
  RV[revoke_peer / revoke_peer_share] --> EV[PeerEvent GrantRevoked / AllGrantsRevoked + TrustEvent SpaceTrustRevoked]
  EV --> P1[projection updated]
  P1 --> P2[write-ops ALPN: next op denied at E1 - immediate]
  P1 --> P3[authorize_blob_access: next fetch DenyNoGrant - immediate]
  EV --> L1[enforce_authorization_once sweep + auth_enforcement_interval]
  L1 --> P1
  EV --> L2[pre-cycle is_share_still_authorized self-stops sync]
  NOTE[namespace secret rotation NOT needed below first hop: downstream edges are app-level] --- P2
```

### Story 79 as the transitive special case

```mermaid
flowchart TD
  A[owner A holds namespace secret] -->|root space S| B[re-sharer B]
  B -->|child domain minted at B| C[grantee C]
  C -->|WriteOp to child-domain owner| B
  B -->|apply as B-local change per-edge provenance| BW[B write domain]
  BW -->|propagates_upstream iff B to A grants Write| A
  BW -.->|B to A is Read: no upward path - Replica insert ReadOnly| BW
  C -.->|rule 1: C never revealed to A| A
```

In the unified model each arrow C→B and B→A is the SAME mechanism: a write op to
the write-domain owner of that space, admitted by a write edge. Story 79's
`propagates_upstream` (Story 79 AC 8) is exactly the W1 rule "the convergence
node publishes further upstream iff its own upstream write edge grants Write".

## §3 Variant comparison (write model)

| Variant                                                 | Model                                                      | Revocable                                 | Write convergence when owner offline              | Effort | Verdict                                                                       |
| ------------------------------------------------------- | ---------------------------------------------------------- | ----------------------------------------- | ------------------------------------------------- | ------ | ----------------------------------------------------------------------------- |
| W1 — uniform operations (recommended)                   | every write is a WriteOp to the space's write-domain owner | yes — event-store edge, deny-by-default   | queued ops + retry; no divergence by construction | M      | chosen — Story 79 is its transitive case                                      |
| W2 — Story-79-only forwarding, direct write with secret | downstream ops only; direct write = secret                 | no — secret leak needs namespace rotation | divergence possible (two writers with secret)     | S      | rejected under rule 5 + decision 3                                            |
| W3 — per-writer write lanes                             | each writer publishes into own lane                        | yes                                       | lane-local convergence; cross-lane merge app-side | L      | rejected — duplicates key/manifest paths (the cost that killed Candidate C/D) |
| W4 — shared writer secret                               | one secret for all writers                                 | no                                        | n/a                                               | —      | rejected (native-blobs analysis)                                              |

Candidate A vs Candidate D (namespace-secret re-share) is settled in
`GGQPA-XXX-202610251130-[Analysis]-transitive-reshare-privacy.md`: A wins on the
owner's key security fact + rule 5; D remains the fallback if "normal write" UX
is preferred over downstream-edge revocability. Not reopened here.

## §4 What changes in Story 79 (reconciliation as special case)

Story 79's AC 1–9 and pinned `three_peer_transitivity.rs` behavior stay valid —
they are the transitive leg of this model. Re-scoped items:

1. **The write-forward ALPN becomes the generic write-ops ALPN.** Story 79 AC 3
   ("distinct ALPN") is satisfied by layer 2's `write-ops/1` channel rather than
   a Story-79-only `protocol/reshare_write.rs`; the sibling's
   `services/reshare_service.rs` becomes the transitive front-end of the
   generic op service. One protocol to audit instead of two.
2. **`issue_ticket(.., "Write")` is deprecated, not extended.** Story 79's
   "only production use" section (sibling row) inverts: the owner's own Write
   grants move onto the write-edge model too (layer 3), so the secret never
   leaves the namespace owner at all. Migration is staged — the existing
   `doc.share(ShareMode::Write)` path stays until the owner grants Write
   exclusively via edges.
3. **New acceptance criteria the special case inherits:** (a) a WriteOp
   referencing an unregistered content hash is rejected and the publisher
   registers (space, hash) before fetch (V6); (b) a revoked write edge stops the
   very next op at the ALPN boundary (E1) and stops content fetch
   (`DenyNoGrant`, V4); (c) ops are applied through `apply_batch` +
   `record_conflict` (V12) so downstream writes get the same conflict treatment
   as local ones.
4. **Per-hash blob lookup looseness (V5) is a known property of the model**, not
   a Story-79 defect: content shared in two spaces is fetchable via either
   grant. Tightening to (space, hash) lookup is a follow-up decision (Open
   Questions), independent of the write model.

Spec impact (`specs/authorization.md`): the write-edge statements (deny-by-default
per op, deadline-aware Cedar evaluation, revocation effect at E1, registration
contract) plus Story 79's transitive statements. ID allocation is provisional:
the transitive-reshare spec patch already reserves AUTH-012 (upward propagation
rule), so write-model statements should take the next free IDs in the
`docs/spec-statement-ids` scheme — proposed AUTH-013 (Write Edge Authorization),
AUTH-014 (Write Operation Admission and Content Registration Contract),
AUTH-015 (Write Edge Revocation Effect), pending a collision check against that
branch before anything lands.

## §5 Risks & Gaps

- **Offline convergence node.** With W1, writers queue ops while the
  write-domain owner is offline (root owner offline ⇒ no root-space writes land;
  B offline ⇒ C's writes wait). Mitigation: explicit queue + retry with status in
  the UI. UNMITIGATED on the availability axis — product-visible trade-off of
  full revocability.
- **E1 is the single decision point.** All write admission converges on one ALPN
  handler; it must be fail-closed on store errors (same posture as
  `authorize_blob_access`'s `DenyStoreError`, `blob_auth.rs:343-348`).
- **Namespace rotation story still owed for first-hop Write grantees** (V1):
  even with edges for new grants, any pre-existing secret-based Write grantee
  requires rotation on revoke (carried from the transitive analysis).
- **Attribution.** Ops carry provenance in `meta` + mirror_state events; upstream
  republish keeps only the per-space author (V11) — upstream-visible downstream
  attribution stays a deliberate rule-1 relaxation, default hidden.
- **Registration race.** Ops referencing content must arrive after registration
  (V6). Batch ops should register all hashes first, then send ops — spec
  statement AUTH-014 should make the ordering normative.

### Unverified claims (honesty markers)

- The three-peer scenario tests were not run in this task (claims pinned by
  reading `three_peer_transitivity.rs` via the staged story; that file is not in
  the 3958b54 tree — it lives on the Story-70 branch).
- iroh-docs claim verified on the 0.99.1 registry source while Cargo.toml pins
  `0.99.0` (semver-compatible); treated as equivalent, not diffed.
- "Ops + app-side apply reproduce iroh's conflict semantics adequately" —
  inferred from `record_conflict`/`apply_batch` reading (V12), not exercised.
- Relay-level metadata leakage remains unaudited (carried).
- V14: `DownloadPolicy` absent from this tree — the native-blobs analysis's F5
  sub-claim needs re-check on the branch it was read from.

## §6 Open questions for baterja

1. Write-model variant: W1 (uniform operations — recommended), W2 (Story-79-only
   forwarding + direct secret write), W3 (per-writer lanes). W1 costs offline
   convergence queuing; W2 gives up revocability.
2. Story 79 handling: rework the story in place so it states the special case
   (recommended — keeps one story, one mechanism) vs. keep Story 79 as-is and add
   a superset write-model story that Story 79 depends on.
3. Blob authorization tightening: change the lookup from per-hash to
   (space, hash) (V5) in this work, or as a follow-up story? Follow-up is
   recommended — it is independent of the write model.
4. Carried from the transitive analysis: are wildcard grants "direct paths" for
   the visibility exception (rule 1)? And does `create_invite`'s capability
   default stay Read? (Recommended: yes to both.)
