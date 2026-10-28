# REASONS Canvas: Transitive Re-Share and Absolute-Privacy Model

## Linked Work Items

- CONFORM-001 — joiner re-share: allowed, currently unspecified
- CONFORM-002 — revocation cascade: non-cascading, currently unspecified
- Story 70 — three-peer scenario tests (PR #45) — harness this Canvas extends
- Owner design decisions 1–5 (binding requirement source, task task)
- Owner revision decisions 2026-10-25 (task task) — Candidate D (B-owned
  namespace) evaluated; upward propagation governed by B→A's capability (the
  "never upward" default is withdrawn)

## R — Requirements

### Goal

A joiner can re-share a space onward along arbitrarily long, private chains with
per-edge capabilities, and the upstream owner never learns about downstream
participants — while downstream writes travel upward to the owner exactly when the
re-sharer's own upstream edge grants `Write` (via that re-sharer), and stay in the
downstream write domain when it grants `Read`.

### In Scope

- Re-share by any joiner (any capability), private by construction (no
  third-party reveal to the upstream owner).
- Per-edge capability freedom: B grants C any capability, including write, even
  when B holds only Read from A.
- Downstream write semantics: C's writes reach B as B's own local changes.
- Upward propagation governed by B→A's capability (owner's correction 2026-10-25):
  B→A `Write` ⇒ C's writes propagate upward to A through B; B→A `Read` ⇒ they stay
  at B. Never a blanket "no upward" rule.
- Non-cascade revocation (A revoking B leaves B→C intact) — codified, not changed.
- Arbitrarily long chains (C→D→…) with the same guarantees.
- Visibility exceptions: direct grant from A, or C opting into discoverability,
  make C visible to A through those direct paths only.
- Spec codification: CONFORM-001/CONFORM-002 become ID'd normative statements in
  `specs/authorization.md`, each bound to a test.

### Out of Scope

- Transport/relay traffic-analysis defence (residual risk only).
- Changing `can_discover` semantics (remains self-disclosure; "peer list sharing"
  is dropped as redundant — see Approach).
- Web UI, performance benchmarking, cross-OS path policy (Story 71 handles that).

### Acceptance Criteria

- [ ] AC 1 — Given B holds Read on S from A, When B creates an invite for C, Then
      the invite is issued without any ownership check and names only B as source
      node; A's peer/trust views do not change. (AUTH-003, AUTH-004)
- [ ] AC 2 — Given B's invite carried `edgeCapability: Write` and B→A is `Read`
      (or B holds no Write upstream), When C redeems it and writes, Then the
      writes materialize on B as B's local changes and A's replica is unchanged —
      no `file:` nor `meta:` entry from the downstream domain enters the shared
      namespace, and no app-level side channel may carry one upward. (AUTH-006,
      AUTH-007)
- [ ] AC 3 — Given a chain A→B→C→D, When each peer lists peers/shares, Then A
      sees only B (or anyone A directly granted / who opted into discoverability),
      B sees A and C, C sees B and D — never transitively. (AUTH-004, AUTH-011)
- [ ] AC 4 — Given C also holds a direct grant from A (or C set discoverable),
      Then A may see C through that direct path only; no view of A ever attributes
      C to B. (AUTH-005)
- [ ] AC 5 — Given A revokes B, Then B→C survives on all nodes and across
      restarts (existing behavior, now normative). (AUTH-008)
- [ ] AC 6 — Given B holds only Read from A, When B grants C Write, Then no code
      path requires the namespace secret for the B→C edge, and no path lets C mint
      anything that A's namespace accepts as a write. (AUTH-006, AUTH-007)
- [ ] AC 7 — Given the spec statements AUTH-003..AUTH-012, Then each is bound to
      at least one test via `/// Spec:` links and `check:spec-links` passes.
      (Story 68 traceability)
- [ ] AC 8 — Given B's own upstream edge to A is `Write`, When a downstream-origin
      write is applied on B, Then B republishes it upward into the shared
      namespace authored by B's per-space author (no downstream author signature,
      no third-party reveal), and given B→A is `Read`, Then no upward path exists
      at all (structural `ReadOnly`, no side channel). (AUTH-012, AUTH-004)

### Non-functional Requirements

- Security: absolute privacy under an adversarial-peer model (rule 5). Structural
  guarantees preferred over filter-based ones.
- Performance: downstream write apply on B must not stall the read-sync loop
  (bounded queue, existing throttle patterns); the upstream republish reuses the
  existing publish path and must be fire-and-forget per applied write.
- Observability: downstream write application and any upstream-quarantine event
  must be visible in activity/telemetry (names in Safeguards).

## E — Entities

```mermaid
classDiagram
    class Space {
      +NamespaceId space_id
      +per-space author
    }
    class TrustGrant {
      +String granter_node_id
      +String grantee_node_id
      +String space_id
      +TrustCaps capabilities
    }
    class TrustCaps {
      +bool can_discover
      +bool can_sync_from
      +bool can_announce_to
    }
    class ReshareEdge {
      +String edge_id
      +String upstream_node
      +String downstream_node
      +EdgeCapability capability
      +bool carries_downstream_writes
      +bool propagates_upstream
    }
    class EdgeCapability {
      +Read
      +Write
    }
    class PeerGrant {
      +String node_id
      +String share_id
      +GrantCapability capability
    }
    class ContentProviderRegistry {
      +providers(space,hash)
    }
    Space "1" --> "*" TrustGrant
    TrustGrant --> TrustCaps
    ReshareEdge --> EdgeCapability
    ReshareEdge --> Space
    PeerGrant --> Space
    ContentProviderRegistry --> Space
```

- **Space** — the shared namespace (`specs/space-identity.md`). Read-only
  reference for this feature except for its per-space author used as write
  provenance and as the author identity of the upward republish hop.
- **TrustGrant / TrustCaps** — directional per-space trust (existing,
  `domain/trust_reducer.rs`). A re-share edge IS a TrustGrant issued by the
  intermediate peer. Invariant: grants are stored only on the granter's and
  grantee's own nodes (`trust:{granter}:{grantee}` streams) — never on third
  parties. Ownership: `services/trust_service.rs`.
- **ReshareEdge (new)** — one hop of a re-share chain: (upstream grant, chosen
  edge capability, provenance id for downstream writes). Purpose: carry "write
  allowed from below, forwarded upward exactly when this node's own upstream edge
  grants `Write`". Invariant: a downstream-origin write is applied on the edge's
  upstream node only and, when republished upward, is re-authored by that node
  (never carrying downstream provenance). `propagates_upstream` is DERIVED from
  this node's own upstream edge/ownership for the same space — not an independent
  knob, so the two cannot disagree. Lifecycle: created with an invite, revoked with
  the invite/entitlement, survives upstream revocation (non-cascade). Ownership:
  `services/reshare_service.rs`.
- **EdgeCapability (new enum)** — `{Read, Write}` chosen per edge by the issuer,
  decoupled from iroh namespace capability (which stays secret-possessed).
- **PeerGrant** — existing local per-(node, share) grant; non-transitive by
  construction (`store/projection_cache.rs:422`). Read-only reference; visibility
  statements bind to it.
- **ContentProviderRegistry** — existing multi-source convergence point; for C
  holding S from A and B it already races both (`sync/multi_source_download.rs`).
  Read-only reference.

## A — Approach

### Chosen Strategy

Candidate A — app-level write-forward with a B-local write domain. Re-share
capability is granted at the app layer (`ReshareEdge`), not by handing out the
iroh namespace secret. Writes from downstream arrive over a dedicated
`/kinhive/reshare-write/1` ALPN and are applied on B as B's own local changes
(mirror + B-local state) with a per-edge provenance author. Upward travel is
governed by B's own upstream capability (owner's correction 2026-10-25): when
B→A is `Write`, B republishes the applied change upward into the shared namespace
as B's own per-space author; when B→A is `Read`, the change stays in B's
downstream write domain and there is no upward path at all — structural, not
filtered: `Replica::insert` errors `ReadOnly` without the namespace secret
(verified in iroh-docs 0.99.1, `sync.rs:205–208`/`383–399`), and B holds A's
secret exactly when A granted `Write`. Rule 1 survives the upward hop because the
republished entry is B-authored: A never sees a downstream author signature or any
third-party identity. Visibility stays exactly as today: local projections +
pair-scoped trust only. "Peer list sharing" is dropped:
`can_discover` already lets a peer reveal itself (self-disclosure,
`trust_service::list_discoverable` filters `grantee == our_node_id`), so a
third-party list would be redundant AND would violate the no-third-party-reveal
rule.

### Rejected Alternatives

- B-owned namespace for the re-share (Candidate D, owner-raised 2026-10-25) —
  B creates/owns its own namespace `N_B` and grants C normal iroh `Write` there,
  so C writes "the normal way" and A's secret never leaves A. Real benefits:
  no new ALPN, native iroh replication/conflict semantics inside `N_B`, native
  C↔D fan-out, free byte-level dedup (iroh-blobs is content-addressed). Not chosen
  because: (1) `Write` = `N_B` secret possession, so C can mint `Write` to peers
  B never vetted, forge/delete any entry in `N_B`, and none of it is revocable
  (a leaked namespace secret can only be rotated away) — below the first hop this
  is strictly weaker than a deny-by-default revocable app edge under rule 5 and
  decision 3; (2) per-edge namespace lifecycle + manifest/key-space churn, the
  cost that already rejected Candidate C (milder if `N_B` carries relPath ops
  only); (3) the conflict benefit degrades at the content/inbox namespace
  boundary, where a cross-namespace merge is app-level anyway; (4) transitively
  D either repeats forwarding per hop (own namespace per hop) or spreads the
  secret down the subtree — no variant is both secret-preserving and
  forwarding-free along an arbitrarily long chain. Fallback if the owner prefers
  "normal write" UX and native fan-out over downstream-edge revocability: D1 with
  `N_B` carrying relPath ops only and per-inbox rotation.
- Namespace-secret delegation + sync filter (Candidate B) — gives a hostile C
  write access to A's copy (rule 5 violation and the owner's key security fact);
  iroh-docs replicates whole entries with no direction check (`sync.rs:623`
  `validate_entry`), so the filter would require forking iroh-docs. Rejected.
- Per-edge derived sub-namespace (Candidate C) — new namespace lifecycle and
  TB-DOC-KEY key-contract churn for a boundary Candidate A gets structurally.
  Rejected for now; revisit if downstream writes must replicate C↔D without B.
  (Candidate D is the same shape with ownership moved to B; its evaluation above
  supersedes this entry's cost analysis.)
- Making `issue_ticket` owner-gated (the other CONFORM-001 resolution) —
  rejected by owner decision 1 (re-share MUST be possible).

### Migration / Rollout

- Backward compatible: existing invites keep `edgeCapability: Read`
  (=`create_invite`'s current hardcoded behavior, `invite_service.rs:39`).
- No data migration: `ReshareEdge` is new event-sourced state
  (`EdgeEvent` variants) with empty initial projections.
- Spec-first: statements land in `specs/authorization.md` in the same PR as the
  code (living-docs rule), each bound to its test.

## S — Structure

### Module / Package Layout

- `packages/backend/src/services/` — business logic (existing convention: no
  HTTP types in services).
- `packages/backend/src/protocol/` — one ALPN per concern (existing convention).
- `packages/backend/src/domain/` — reducers + events (existing convention).
- `packages/backend/tests/` — integration tests with the Story 70 N-peer harness.

### New Files

- `packages/backend/src/protocol/reshare_write.rs` — write-forward ALPN handler
  and client helper.
- `packages/backend/src/services/reshare_service.rs` — edge capability grant,
  downstream write apply, upstream republish gate (`propagates_upstream`).
- `packages/backend/src/domain/edge_reducer.rs` — `EdgeEvent`/`EdgeState` for
  `ReshareEdge` (event-sourced like `trust_reducer.rs`).
- `packages/backend/tests/reshare_privacy.rs` — chain-privacy, write-boundary and
  upward-propagation scenarios.

### Modified Files

- `packages/backend/src/services/invite_service.rs` — `create_invite` gains
  `edge_capability`; invite carries it (string repr extension in
  `domain/space_invite.rs`).
- `packages/backend/src/services/share_service.rs` — `issue_ticket` gains an
  explicit capability source: edge capability for re-shares, namespace secret only
  for the creator's own Write tickets.
- `packages/backend/src/handlers/invites.rs`, `handlers/join_pipeline.rs` —
  plumb `edgeCapability` through create/redeem; `record_peer_grants` records the
  edge's provenance author.
- `packages/backend/src/fs/watcher.rs` / `services/share_service.rs` apply path —
  downstream-origin writes are marked (per-edge author), excluded from upstream
  publish while the upstream edge is `Read`, and republished as B's per-space
  author when it is `Write`.
- `specs/authorization.md` — new § "Transitive Re-Share and Privacy" with
  AUTH-003..AUTH-012; § "Peer Revocation" gains AUTH-008.
- `packages/backend/tests/three_peer_transitivity.rs` — add visibility
  assertions (AC 1/3/4) to the existing pinned scenarios.

### External Contracts

- HTTP: `POST /api/invites/create` request gains optional `edgeCapability`
  (`"Read" | "Write"`, default `"Read"`). `GET /api/peers`, `GET /api/sharePeers`
  shapes unchanged (privacy is preserved by construction, not by new fields).
- ALPN: `/kinhive/reshare-write/1` — JSON ops `{spaceId, relPath, op:
put|delete, meta}` with a bounded payload (mirror `content_announce.rs`
  conventions). No per-edge iroh namespace is created (Candidate D rejected).
- Events: `EdgeEvent::{EdgeCreated, EdgeCapabilityUpdated, EdgeRevoked,
DownstreamWriteApplied, UpstreamWriteRepublished}` on `edge:*` streams.
- Spec IDs: `AUTH-003`..`AUTH-012` (continuing the `AUTH-NNN` scheme from branch
  `docs/spec-statement-ids`).

## O — Operations

// packages/backend/src/services/reshare_service.rs
`pub async fn create_reshare_edge(state: &AppState, space_id: &str,
    grantee_node_id: &str, capability: EdgeCapability) -> Result<ReshareEdge,
    AppError>`

- Preconditions: this node holds an active grant for `space_id` (any capability);
  grantee is a valid `EndpointId`; no identical active edge exists.
- Postconditions: `EdgeCreated` emitted; the edge's provenance author created
  (per-space, reuse `docs.author_create` pattern from `join_pipeline.rs`);
  `propagates_upstream` derived from this node's own upstream edge/ownership for
  `space_id`; subsequent invites for this edge carry `capability`.
- Side effects: event append (`emit_strict`); author persisted in `mirror_state`.
- Error modes: `AppError::bad_request` on invalid ids; `AppError::conflict` on
  duplicate edge; `AppError::internal` on store failure.

// packages/backend/src/protocol/reshare_write.rs
`pub async fn reshare_write_accept(conn: iroh::endpoint::Connection)
    -> Result<(), AcceptError>`

- Preconditions: remote holds an active `ReshareEdge` toward us for the claimed
  space with `Write` (deny-by-default, like `blob_auth.rs`).
- Postconditions: each accepted op handed to `apply_downstream_write`; stream
  closed; no namespace publication performed here.
- Side effects: mirror filesystem writes (via `sync::apply_batch`); registry/blob
  index updates; `DownstreamWriteApplied` events.
- Error modes: malformed payload → warn + close (fire-and-forget convention);
  unauthorized edge → reject before any disk write; oversized payload → abort
  (bounded like `MAX_PAYLOAD_BYTES` in `content_announce.rs`).

// packages/backend/src/services/reshare_service.rs
`pub async fn apply_downstream_write(state: &AppState, edge: &ReshareEdge, op:
    DownstreamOp) -> Result<AppliedWrite, AppError>`

- Preconditions: edge active with `Write`; path is a canonical relative path
  (Story 71 `SafeRelativePath` rules apply).
- Postconditions: file materialized under the share's root as a B-local change,
  recorded in `mirror_state` with the edge's provenance author; while this node's
  upstream grants `Read` only, the shared namespace contains NO entry from the
  downstream domain (AUTH-007); when it grants `Write`, the change is queued for
  `propagate_upstream_write`.
- Side effects: filesystem write; `mirror_state` upsert; optional content-announce
  to B's own grantees that hold `can_announce_to` (pair-scoped).
- Error modes: `AppError::bad_request` on unsafe path; `AppError::forbidden` on
  non-Write edge; IO errors logged and surfaced as sync error state.

// packages/backend/src/services/reshare_service.rs
`pub async fn propagate_upstream_write(state: &AppState, applied: &AppliedWrite)
    -> Result<Option<RepublishedWrite>, AppError>`

- Preconditions: the applied write's edge has `propagates_upstream` (derived: this
  node's own upstream edge grants `Write`, or this node owns the space); this node
  holds the upstream namespace capability (it does exactly then — verified: iroh
  `Write` = secret possession).
- Postconditions: the change is inserted into the shared namespace authored by
  THIS node's per-space author — never by the downstream provenance author
  (AUTH-012 + AUTH-004); `UpstreamWriteRepublished {space, edge_id}` emitted;
  returns `None` (no-op, no retry) when `propagates_upstream` is false.
- Side effects: `doc.set_bytes`-style insert reusing the `fs/watcher.rs::
ingest_file` publish path; optional content-announce on the existing targets.
- Error modes: `InsertError::ReadOnly` → log + drop (defensive: treat as "upstream
  is Read"; never fall back to a side channel); store/IO failures surfaced as sync
  error state.

// packages/backend/src/services/invite_service.rs (changed)
`pub async fn create_invite(state: &Arc<AppState>, space_id: &str,
    edge_capability: EdgeCapability, expires_at: Option<String>,
    constraints: Option<Vec<TicketConstraint>>) -> Result<CreatedInvite, AppError>`

- Preconditions: as today (share open on this node) + the node holds an active
  grant or ownership of `space_id`.
- Postconditions: ticket minted at the node's own iroh capability (unchanged
  ceiling at the transport layer), invite carries `edge_capability` and ONLY this
  node as `source_nodes` (privacy invariant, `invite_service.rs:54–62`).
- Side effects: ticket/entitlement events; activity record.
- Error modes: as today; `AppError::conflict` when the underlying ticket is
  revoked (existing behavior, `share_service.rs` re-issue path).

Call sequence (re-share + downstream write + upward rule):

```mermaid
sequenceDiagram
    participant C
    participant B
    participant A
    B->>B: create_reshare_edge(S, C, Write)
    B->>C: invite (source=B only, edgeCapability=Write)
    C->>B: claim_remote_entitlement (ALPN)
    C->>B: reshare_write op (file put)
    B->>B: apply_downstream_write (mirror + provenance author)
    alt B→A is Write
        B->>A: propagate_upstream_write (authored by B's per-space author)
        Note over B,A: A sees B-authored entries only — no downstream signature
    else B→A is Read
        Note over B,A: no upward path (structural ReadOnly) — A's replica unchanged
    end
    A->>A: /api/peers shows B only (unchanged)
```

## N — Norms

- Normative statement IDs (`AUTH-NNN`) with `MUST`/`MUST NOT` wording, each bound
  to a test — Story 68 traceability (`specs/conformance-audit.md` § checklist;
  `docs/spec-statement-ids` branch starts the scheme with AUTH-001/002).
- Proposed statements for `specs/authorization.md` § "Transitive Re-Share and
  Privacy" (codifying CONFORM-001/002 and owner decisions 1–5 plus the
  2026-10-25 revision):
  - **AUTH-003** A peer holding any active grant for a share MAY issue further
    grants (re-share) for that share; issuance MUST NOT require ownership.
  - **AUTH-004** A re-share MUST NOT reveal the downstream grantee to any
    upstream peer. Node-visible surfaces (`/api/peers`, `/api/sharePeers`, trust
    views) MUST reflect only this node's own grants and its own trust pairs.
  - **AUTH-005** An upstream peer MAY see a downstream peer only via a direct
    grant to that peer or that peer's own discoverability opt-in; such visibility
    MUST NOT be attributable to the re-share path.
  - **AUTH-006** A re-share edge MAY carry any `EdgeCapability`, independent of
    the issuer's own capability on the share.
  - **AUTH-007** Downstream-origin writes MUST be applied only on the immediate
    upstream node of the edge. While that node's own upstream capability is `Read`
    or absent, such writes MUST NOT enter the shared namespace and MUST NOT
    propagate further upstream by any path (including app-level side channels).
  - **AUTH-008** Revoking a peer's grants MUST NOT revoke grants that peer issued
    to third parties (non-cascade).
  - **AUTH-009** Re-share chains MAY be arbitrarily long; every hop MUST satisfy
    AUTH-004..AUTH-008 and AUTH-012.
  - **AUTH-010** Privacy guarantees MUST hold against an adversarial peer
    (fail-closed defaults; no third-party state exchange).
  - **AUTH-011** `can_discover` is self-disclosure only; a peer's grant list MUST
    NOT be shared with third parties.
  - **AUTH-012** A downstream-origin write applied at a node MUST be propagated
    further upstream exactly when that node's own upstream edge grants `Write` (or
    the node owns the share). The propagated entry MUST be authored by the
    propagating node's per-space author and MUST NOT carry downstream provenance
    (AUTH-004). When the upstream edge grants `Read` only, no upward path may
    exist.
- Error handling: `AppError` + `Result` in services (existing pattern,
  `services/peer_service.rs`).
- Event sourcing: new state via `*_reducer.rs` + `emit_strict` (existing pattern,
  `domain/trust_reducer.rs`).
- Testing: `packages/backend/tests/`, Story 70 harness (`tests/common/support.rs`),
  `/// Spec:` links enforced by `check:spec-links`.
- Comments: no narrative comments; self-explanatory code (standing repo rule).

## S — Safeguards

### Unit Tests

- `packages/backend/src/domain/edge_reducer.rs` (tests) — EdgeCreated →
  capability update → EdgeRevoked folding; downstream-write accounting;
  `propagates_upstream` derivation from the node's own upstream edge; reducer
  purity (replay equivalence, per `specs/authorization.md` § Event Compaction).
- `packages/backend/src/services/reshare_service.rs` (tests) — deny-by-default
  on write-forward without an active Write edge; path safety (Story 71
  `SafeRelativePath`); republish authored by the local per-space author only;
  `ReadOnly` insert → dropped, never retried through a side channel.

### Integration / Contract Tests

- `packages/backend/tests/three_peer_transitivity.rs` (extend) — assert A's
  `/api/sharePeers` and `/api/peers` do NOT contain C after B's re-share
  (AC 1/3; AUTH-004) and the existing ceilings/revocation keep passing.
- `packages/backend/tests/reshare_privacy.rs` (new, Story 70 harness) —
  AC 2: downstream write lands on B and A's namespace entries are unchanged while
  B→A is Read (and no side channel moves one up); AC 8: with B→A Write the write
  reaches A authored by B (entry author = B's per-space author, never C's), and
  with B→A Read nothing reaches A; AC 4: direct-grant/discoverable exception shows
  C only via the direct path; chain A→B→C→D visibility per node (AC 3); AC 5
  non-cascade already covered by
  `revoking_the_middle_peer_does_not_cascade_to_third_peer` (kept).
- `packages/backend/tests/multi_source_download.rs` — C with S from A and B keeps
  racing both providers (regression; `filter_trusted_providers` unchanged).

### Static / Lint Rules

- `check:spec-links` — every new test carries `/// Spec: specs/authorization.md §
"Transitive Re-Share and Privacy"` (AC 7).
- `scripts/check-spec-ids.sh` — AUTH-003..AUTH-012 present, no orphans
  (Story 68 step 6 hard gate).
- Existing advisory SPDD lint + secret/private-data guards (repo hooks).

### Observability

- Activity events: `DownstreamWriteApplied {space, edge_id}`,
  `UpstreamWriteRepublished {space, edge_id}`, `ReshareEdgeCreated/Revoked`,
  `UpstreamQuarantine {space, reason}` (metric counters
  `upstream_quarantine_total`, `upstream_write_republished_total`; log field
  `provenance=edge:<id>`).
- No new fields in `/api/peers` payloads (privacy: absence of state is the
  guarantee).

### Rollback Plan

- Feature-gate the write-forward ALPN registration and `edgeCapability` parsing
  (`RESHARE_WRITE=0` restores invite-only-Read behavior); events remain valid and
  simply stop folding new edges. No schema migration to revert; rollback = config
  off + redeploy, or revert PR (spec statements travel with the code per the
  living-docs rule).

## Consistency Findings

1. **Owner decision 2 vs current minting mechanism (must fix before implement).**
   Today's "cap at the joiner's capability" is namespace-secret possession
   (`share_service::issue_ticket` → `doc.share` → iroh-docs
   `export_secret_key` errors `ReadOnly`; pinned by
   `three_peer_transitivity.rs:217–257`). It forbids exactly what decision 2
   requires (B grants C Write while B holds Read). Candidate A resolves it by
   decoupling `EdgeCapability` from the iroh capability — no contradiction remains
   between Approach and Operations. Candidate D would resolve it by adding a second
   namespace (its own cost, see Rejected Alternatives).
2. **The upward rule is unenforced anywhere today.** Nothing in `fs/watcher.rs`,
   `sync/`, or iroh-docs filters by origin/direction (`validate_entry` checks
   namespace + signature + timestamp only). The Read-side boundary is structural
   (`Replica::insert` → `ReadOnly`), but the Write-side republish
   (`propagate_upstream_write`) is new behavior; AUTH-007/012 therefore specify
   behavior not currently implemented and must land WITH their tests (AC 2/8/7).
3. **Previously deferred sub-case — now ANSWERED by the owner (2026-10-25).**
   "If B's edge to A is itself Write, are C's writes still forbidden upward?" —
   No: they propagate upward to A via B (AUTH-012), re-authored as B. The former
   "never insert downstream-origin writes into the namespace regardless" wording is
   withdrawn; AC 2 and AC 8 now encode the two branches of the rule.
4. **Every acceptance criterion has at least one test in Safeguards** — AC 1→
   extended `three_peer_transitivity.rs`; AC 2/3/4/8→`reshare_privacy.rs`;
   AC 5→existing cascade test; AC 6→unit tests (edge minting without secret) +
   `reshare_privacy.rs`; AC 7→`check:spec-links`/`check-spec-ids`. No violation.
5. **Every new file in Structure appears in Operations** (`reshare_write.rs`,
   `reshare_service.rs`, `edge_reducer.rs`) or is pure data/protocol glue —
   satisfied; `reshare_privacy.rs` is covered under Safeguards per convention.
   `propagate_upstream_write` is specified in Operations under the AUTH-012
   mapping.
6. **Read-only reference entities** (`PeerGrant`, `ContentProviderRegistry`,
   `Space`) are used by AUTH-004/AC 3 and the multi-source regression — marked
   read-only in E.
