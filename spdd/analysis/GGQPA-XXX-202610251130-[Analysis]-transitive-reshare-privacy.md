# Analysis: Transitive Re-Share and Absolute-Privacy Model

## Business Input

Source: owner's binding design decisions from review comments on the transitive
re-share / privacy model (task task), plus the owner's revision decisions
(task task): (a) evaluate a "B-owned namespace" candidate (Candidate D),
(b) the upward-propagation rule is governed by B→A's capability — the earlier
"downstream writes NEVER travel upward" default is OVERRIDDEN. Also the verified
current state recorded in `specs/conformance-audit.md` CONFORM-001/CONFORM-002
(Story 70 AC 1/3, PR #45/#47). All artifacts in English. Staging only — no repo
commit, no push.

**Goal.** Make joiner re-share a first-class, private capability of Kinhive:
any joiner can re-share a space onward along arbitrarily long chains, with edge-level
capability freedom and ABSOLUTE privacy — the upstream owner never learns about
downstream participants — while downstream writes land in the downstream write
domain and travel upward only through the re-sharer's own upstream capability
(Write ⇒ propagate up via B; Read ⇒ stay at B).

**Key security fact (owner-raised, drives the candidate comparison).** Plain iroh
`Write` cannot simply be re-shared: iroh `Write` = namespace-secret possession, so
handing C `Write` on A's namespace would hand C A's namespace secret — a real leak
(the reason today's `issue_ticket` ceiling exists at all). Every design must keep a
namespace's secret with that namespace's owner and never move a secret across a
re-share boundary. Candidate D was conceived exactly to satisfy this for A's secret;
its own cost is that a namespace-backed `Write` spreads that namespace's secret to
its Write grantees (see Strategic Approach).

**In-scope items (owner's decisions, binding):**

1. A joiner (any capability, e.g. Read) MUST be able to re-share. The re-share is
   PRIVATE: the original owner A MUST NOT learn that B shared S to C (no
   third-party reveal). Exception: if C also holds a direct grant from A, or C opts
   into being discoverable, A may see C — but only through those direct paths,
   never via B.
2. B may grant C whatever capabilities B wants (even write, though B holds only
   read from A). Writes by C propagate to B (like B's own local changes). Whether
   they then travel further upward is governed by B's own edge to A: **Write ⇒
   C's writes propagate upward to A through B; Read ⇒ they stay in B's downstream
   write domain.** B treats C's writes as B's own local changes throughout.
   (Owner's correction 2026-10-25: the earlier "NOT upward to A" wording is
   OVERRIDDEN — the governing factor is B→A's capability, not a blanket ban.)
3. A revoking B does NOT affect B's re-share to C — B→C lives on, A has no say
   (non-cascade revocation).
4. C may re-share onward to D; the chain is arbitrarily long and private (unless
   other trust is in effect).
5. Privacy is ABSOLUTE — it is p2p, every peer can become an enemy.

**Out-of-scope (implied):** changing what `can_discover` means (self-disclosure is
kept), transport-level traffic analysis defence (residual risk only), Web UI work.

**Constraints:** ground every claim in real code; no invented functions. Normative
output is spec text with stable IDs bound to tests (Story 68 scheme).

**Sources of truth used:** tree at `<data-dir>/cache/scratch/wt70`
(`feat/three-peer-tests` @ c0b63ee = origin/master + Story 70 tests), cross-checked
against `<data-dir>/cache/scratch/wt68id` (`docs/spec-statement-ids`) for the spec-ID
scheme. The main checkout `<data-dir>/home/kinhive` (branch
`fix/hotpatch-health-check-401` @ 3958b54) does NOT yet contain
`specs/conformance-audit.md` or `packages/backend/tests/three_peer_transitivity.rs`
— both live on branches merged/pending since that branch point. Verified claims
below cite the wt70 tree.

## Linked Work Items

- CONFORM-001 — `specs/authorization.md` is silent on joiner re-share
  (`specs/conformance-audit.md` § Findings Log)
- CONFORM-002 — `specs/authorization.md` is silent on revocation cascade (same file)
- Story 70 — three-peer scenario tests (PR #45), whose AC 1–3 produced those findings
- Owner review decisions 1–5 above (this feature's requirement source)
- Owner revision decisions (task task) — Candidate D (B-owned namespace)
  evaluation + corrected upward-propagation rule (up iff B→A is Write)
- Story 312 — records the downstream-visibility rule and its Not-met status
  (`specs/authorization.md` AUTH-031, TRUST-006; open question 2 closed)

## Project Fingerprint

- Rust workspace; backend `packages/backend` (axum HTTP API + iroh 1.0.0-rc.0 /
  iroh-docs 0.99.1 P2P doc sync + iroh-blobs), event-sourced domain layer
  (`domain/*_reducer.rs` + `emit_strict` into SQLite `events`), SQLite projections
  (`store/projection_cache.rs`).
- Entry points: HTTP `/api/*` handlers (`handlers/`), iroh ALPN protocols
  (`protocol/`: entitlement-claim, trust-announce, content-announce), background
  loops (read-sync, authorization enforcement).
- Conventions: specs are living docs under `specs/*.md`; normative statements carry
  IDs (`AUTH-NNN` scheme started on branch `docs/spec-statement-ids`); tests bind
  statements via `/// Spec: specs/<file>.md § "<heading>"` (Story 68,
  `check:spec-links`). Integration tests in `packages/backend/tests/` with an
  N-peer harness (`tests/common/support.rs`, `three_peer_transitivity.rs`).

## Relevant Codebase Surface

- `specs/authorization.md` § "Directional Trust Model" — `TrustCaps
{can_discover, can_sync_from, can_announce_to}`, wildcard grants, privacy
  guarantee ("A peer is never discoverable unless they explicitly grant
  discoverability. No third party can reveal a peer's existence.").
- `packages/backend/src/services/invite_service.rs` — `create_invite` (always
  issues `"Read"`: "Always read-only: write capability is a separate trust
  concern.", line 39–41) and `redeem_invite` (rebuilds `DocTicket` with
  `Capability::Read(space_id)` and `source_nodes = [issuing node]`, so the joiner
  connects ONLY to the issuer).
- `packages/backend/src/handlers/invites.rs` — `/api/invites/create` calls
  `create_invite` with no ownership check (lines 27–40).
- `packages/backend/src/services/share_service.rs::issue_ticket` (line 1090+) —
  no ownership/capability check; mints via `doc.share(ShareMode::…)`.
- `packages/backend/src/handlers/join_pipeline.rs::record_peer_grants` (≈line
  345–405) — on the JOINER, per ticket peer: `PeerEvent::GrantCreated` +
  `TrustEvent::SpaceTrustGranted {granter: peer, grantee: us, can_discover: true,
can_sync_from: true, can_announce_to: false}` — all local events.
- `packages/backend/src/store/projection_cache.rs::list_projected_peers_with_grants`
  (422–435) — `peer:*` streams with `active_grants > 0`, i.e. only THIS node's own
  grant events (non-transitive projection).
- `packages/backend/src/handlers/peer_api.rs` — `peers_list` (`/api/peers`,
  trust pair `trust:{peer}:{us}` only) and `share_peers` (`/api/sharePeers` →
  `projected_peer_grants_for_share`).
- `packages/backend/src/services/peer_service.rs` — `list_peers_with_grants`,
  `revoke_peer` (node-local `GrantRevoked`/`AllGrantsRevoked`/`SpaceTrustRevoked`
  events), `enforce_authorization_once` (local sweep).
- `packages/backend/src/sync/multi_source_download.rs` — `get_bytes_multi_source`
  → `providers_for` → `filter_trusted_providers` (requires
  `trust:{provider}:{us}.can_sync_from` for the space) → `race_providers` (first
  success wins).
- `packages/backend/src/store/content_provider_registry.rs` — in-memory
  `(space, hash) → providers`; `register_batch` from content-announce receipts and
  manifest fetch.
- `packages/backend/src/protocol/content_announce.rs` — payload
  `{space_id, content_hashes}` only (no third-party identity); targets =
  `eligible_announce_targets` = OUR outgoing grants with `can_announce_to`.
- `packages/backend/src/protocol/trust_announce.rs` — receiver stores pair-scoped
  `trust:{remote}:{us}` grants; sender helper `announce_trust_to_peer` sends only
  `build_announcement_for_peer` pair grants. NOTE (verified by grep): no production
  caller of `announce_trust_to_peer` exists yet — the push path is unwired.
- `packages/backend/src/services/trust_service.rs::list_discoverable` — includes
  only rows where `grantee == our_node_id` (self-disclosure semantics confirmed).
- `packages/backend/src/fs/watcher.rs::ingest_file` (213–278) — local changes →
  `doc.set_bytes(ctx.author, …)` (namespace-signed entries, no provenance marker).
- `packages/backend/src/services/share_service.rs::setup_root_path` (via
  `handlers/join_pipeline.rs`) — Write join → `start_bidirectional_sync` (watcher +
  read-sync); Read join → `start_read_sync_background` only (mirror, no local
  publish path).
- `packages/backend/tests/three_peer_transitivity.rs` — pins: Read joiner CAN
  re-share (line 111–129); second-generation access is capped at Read and
  `issue_ticket(..., "Write")` fails for joiners, succeeds for the owner
  (217–257); revocation is local/non-cascading and survives restarts (301–407).
- iroh-docs 0.99.1 (vendored at `~/.cargo/registry/src/…/iroh-docs-0.99.1`):
  `api/actor.rs::doc_share` (385) → `export_secret_key` → `ReplicaAction::
ExportSecretKey` → `capability.secret_key()` errors `ReadOnly` for read replicas
  (`sync.rs:205–208`) — this is the actual ceiling mechanism; `Replica::insert`
  (`sync.rs:383–399`) also requires the namespace secret
  (`InsertError::ReadOnly` "Attempted to insert to read only replica");
  `insert_remote_entry`/`validate_entry` (`sync.rs:427–445`, `623–645`) verify
  only namespace + signature + timestamp — NO capability, authorization or
  direction check on replicated entries.

## Domain Concepts

### Reuse

- **TrustGrant / TrustCaps** (`domain/trust_reducer.rs`, `specs/authorization.md`
  § "Directional Trust Model") — per-space, directional, event-sourced. Re-share
  edges are the same concept: B→C is a `TrustGrant` issued by B.
- **Grant (peer grant)** (`peer_grant_store`, `PeerEvent::GrantCreated`) — per
  (node, share, capability) local projection; already non-transitive.
- **Entitlement + ticket** (`share_service::issue_ticket`,
  `domain/ticket_reducer.rs`) — the minting surface a re-share uses.
- **ContentProviderRegistry + multi-source download** — already the convergence
  point when a node holds a share from several providers.
- **Per-space author** (`join_pipeline::setup_root_path`,
  `share_service::resolve_space_author`) — per-space write identity, the natural
  provenance anchor for downstream writes AND the required author identity on the
  upward republish hop (no third-party reveal, rule 1).

### Extend

- **`issue_ticket` / `create_invite`** — extend from "hardcoded Read, ceiling by
  secret possession" to "edge capability chosen by the issuer" (owner decision 2),
  keeping the privacy property that the invite names only the issuer as source node.
- **Peer/visibility projections** — unchanged semantics, but now explicitly
  normative: visibility = own grants + own trust pairs + self-disclosure only.
- **Read-sync / mirror apply** — gains an explicit downstream-write apply path on
  B (C's writes materialize as B-local changes) and an explicit upstream republish
  path gated by B's own upstream capability (Write ⇒ republish into the shared
  namespace as B's per-space author; Read ⇒ no publish path exists — structural,
  `Replica::insert` errors `ReadOnly`).

### Introduce (justified)

- **ReShareEdge / write-forward channel** — no existing concept carries "a write
  from a downstream grantee, applied at the upstream peer, and published further
  upstream exactly when that peer's own upstream capability is Write". The iroh
  namespace cannot express the edge capability without becoming a per-edge
  namespace (Candidate D, see Strategic Approach); verified: replicated entries
  have no capability/direction semantics. A new app-level write channel and a
  provenance marker are therefore required. Justified because owner decision 2 and
  the corrected upward rule are unenforceable in the current model.
- **Downstream-write provenance** (per-edge author id / reserved key namespace on
  B only) — to implement "B treats C's writes as B's own local changes" without
  leaking them into the shared namespace, and to drive the upward decision
  (republish iff B's upstream grants Write) while keeping C's identity out of the
  upstream namespace entirely.

### Business Rules (discovered + proposed)

- Re-share issuance is not owner-gated (verified: `handlers/invites.rs`,
  `issue_ticket`). Pinned by `read_joiner_re_share_outcome_is_pinned`.
- Minted capability today = what the issuer can express as an iroh capability
  (`Read` always via invites; `Write` only with the namespace secret). Verified at
  the iroh-docs layer, not just app code.
- Revocation is node-local and non-cascading (verified:
  `peer_service::revoke_peer`, `enforce_authorization_once`).
- Visibility is local-projection only (verified: `projection_cache.rs:422`,
  `peer_api.rs`).
- Blob access is deny-by-default per requesting peer's own projected grants
  (`specs/authorization.md` § "Blob-Level Authorization", `blob_auth.rs:336`).
- **Upward propagation (owner-ruled 2026-10-25):** governed by the propagating
  node's own upstream capability — Write ⇒ propagate up; Read ⇒ no upward path.
  NOT a blanket "never upward" rule.

## Strategic Approach

### Candidates

**A — App-level write-forward with a B-local write domain (recommended).**
B grants C "write" as an APP-level edge capability (not the iroh namespace secret).
C sends writes to B over a dedicated ALPN (write-forward); B applies them as its
own local mirror changes with a per-edge provenance author. Upward travel is then
governed by B's own edge to A (owner's corrected rule): when B→A is `Write`, B
republishes the applied change upward into A's namespace as B's own per-space
author; when B→A is `Read`, the change stays in B's downstream write domain and no
upward path exists at all (`Replica::insert` errors `ReadOnly` — verified). The
republished entry never carries C's author signature, so rule 1 (no third-party
reveal) holds even on the upward hop: A sees B-authored entries only.

- Key changes: new `protocol/reshare_write.rs` ALPN; `services/reshare_service.rs`
  (edge capability grant/apply/upstream republish); extend `create_invite`/
  `issue_ticket` with an `edge_capability` parameter; `ReshareEdge.propagates_upstream`
  derived from the node's own upstream edge; spec statements in
  `specs/authorization.md` (AUTH-007 + new AUTH-012).
- Trade-offs: C's writes are not namespace-replicated to C's own re-sharees except
  through B (B is the convergence point — consistent with rule 2's "like B's own
  local changes"); a new protocol surface whose apply/conflict semantics must be
  implemented app-side (what iroh-docs gives free inside one namespace); effort M.
  The Write-edge upward hop exposes downstream _content_ to A (identity privacy
  intact, content correlation is residual — inherent in the owner's rule, not a
  flaw of A).

**B — Delegate the namespace secret + provenance filter at sync.**
B (holding Write) re-mints Write tickets to C; a filter on B drops downstream
entries before they replicate to A.

- Rejected: iroh-docs replicates whole signed entries with no direction semantics
  (verified `validate_entry`), so the filter cannot live inside iroh without forking
  it; giving C the namespace secret lets C write directly into A's copy (violates
  the owner's key security fact and rule 5 even with an honest B, and trivially
  with a hostile C); effort L.

**C — Per-edge derived sub-namespace (C writes into a B-scoped child namespace
that A never syncs).**

- Rejected for now: new namespace lifecycle, manifest/key-space changes, and TB-DOC-KEY
  story-68/71 key contract churn for a benefit Candidate A gets cheaper; effort L.
  Candidate D is the same shape with different ownership (see below), so this
  rejection carries over to D's cost side.

**D — B-owned namespace for the re-share (owner's candidate; evaluated, not
chosen).** B creates and owns its OWN iroh namespace `N_B` for the re-share and
grants C normal iroh `Write` to THAT namespace (`N_B`'s secret, never A's). C
writes "the normal way" — ordinary iroh-docs sync into `N_B` — and A's namespace
secret never leaves A (the owner's key security fact is satisfied for A). B, holding
`N_B`'s secret, reads C's entries and forwards them upward per the same
governed-by-B→A rule.

- What D genuinely buys: no new ALPN (smaller protocol surface, effort moves from
  protocol code to namespace plumbing); inside `N_B`, signed entries, replication,
  timestamps and iroh's conflict semantics come for free; C↔D fan-out of downstream
  writes is native iroh sync; iroh-blobs is content-addressed, so byte-level dedup
  across namespaces is free (the churn is entry/manifest-level, not byte-level —
  an honest correction to the "multi-namespace content dedup" concern).
- What D costs:
  (i) **Namespace lifecycle per re-share edge.** One namespace per edge per hop
  (an N-hop chain = N namespaces) with create/rotate/retire and manifest/key
  mapping — the same class of churn that made Candidate C expensive (TB-DOC-KEY
  story-68/71 contract), though milder than C if `N_B` carries only relPath write
  ops and not a re-keyed copy of the content.
  (ii) **`Write` = `N_B` secret possession.** Granting C `Write` hands C `N_B`'s
  secret; C can then mint `Write` tickets to peers B never vetted (D, strangers),
  forge or delete any entry in `N_B` including other children's writes, and B cannot
  revoke any of it — a leaked namespace secret cannot be taken back (revocation
  needs namespace rotation). Transitively, C re-sharing onward spreads `N_B`'s
  secret further (variant D2) unless every hop mints its own namespace (variant
  D1). Under rule 5 ("every peer can become an enemy") and decision 3
  (non-cascade revocation) this is strictly weaker than Candidate A's
  deny-by-default, per-edge revocable app channel.
  (iii) **The claimed conflict/apply benefit degrades exactly at the boundary.**
  The share's content lives in A's namespace; `N_B` holds downstream writes.
  Reconciling "file exists in S_A, edited in N_B" across two namespaces is an
  app-level cross-namespace merge anyway — so D does not get iroh's conflict
  handling for free where it matters most. Reads also become two-namespace
  (content from S_A via B as provider + writes from `N_B`), which is new
  apply/manifest logic in `multi_source_download`/projection terms.
  (iv) **Transitively D does not remove the forwarding machinery.** D1 (each hop
  owns an inbox namespace) = per-hop namespace PLUS per-hop forwarding = Candidate
  A's mechanism with extra churn; D2 (spread the inbox secret down the subtree) =
  no forwarding but unrevocable, forgeable, mintable-by-strangers. There is no D
  variant that is both secret-preserving and forwarding-free along an arbitrarily
  long chain (owner decision 4).
- Verdict: D is defensible under a relaxed threat model (short chains, trusted
  subtree) and it is a real improvement in write UX. Under the owner's own key
  security fact plus rule 5, D2 is disqualified and D1 buys no authority advantage
  over A while adding namespace/manifest churn.

### Recommendation

Candidate A — re-affirmed after evaluating D. It is the only candidate where both
boundaries are structural: downstream writes physically cannot reach A while B→A is
`Read` (`Replica::insert` → `ReadOnly`), and when B→A is `Write` the upward
republish is a normal write by a peer A itself granted `Write` (A accepted that
risk; A's secret stays with A's chosen grantee only). It keeps every namespace's
secret with its owner AND keeps every downstream edge revocable at the app layer —
Candidate D can only have one of the two along a chain.

### Rationale

- The owner's key fact (iroh `Write` = namespace-secret possession) rules out
  re-sharing `Write` on A's namespace (Candidate B) and is the reason D needs a
  second namespace at all; A needs neither — `EdgeCapability` is decoupled from any
  secret.
- Revocation quality: A's downstream edges are deny-by-default and revocable;
  D's are secrets that can be re-minted by any holder and cannot be revoked. Under
  decision 3's spirit (revocation semantics matter) A is strictly better below the
  first hop.
- The churn that rejected Candidate C (namespace lifecycle, key/manifest contract)
  is Candidate D's cost too, only milder; while A's cost (one bounded ALPN +
  apply/conflict logic) is contained in one module and reuses the existing
  mirror/apply machinery on B.
- The corrected upward rule is expressible in A with one derived flag
  (`propagates_upstream` = B's own upstream grants `Write`) and a republish step
  that reuses `fs/watcher.rs::ingest_file`'s `doc.set_bytes(ctx.author, …)` path —
  and is structural in the Read case.
- D's genuine benefits are credited: smaller protocol surface, native C↔D fan-out,
  signed entries, free byte dedup. If the owner prefers "normal write" UX and
  native fan-out over downstream-edge revocability, D1 is the fallback to build —
  with `N_B` carrying relPath ops only (never content), and a rotation story per
  inbox namespace.

## Risks & Gaps

### Technical Risks

- **Convergence semantics of downstream writes.** C's writes live on B (and fan
  out through B's re-sharees per rule 2's "like B's own local changes"). If B goes
  offline, downstream writes are unavailable to C/D until B returns — Mitigation:
  define B as the write-domain convergence point explicitly in the spec; when B→A
  is `Write` the upward republish also lands them on A, which mitigates the
  upstream-side availability only (downstream peers still sync through B by the
  privacy rule). Optional later: C-side cache. UNMITIGATED for the downstream side
  (product decision needed, see Open Questions).
- **Hostile intermediate peer.** An adversarial B can forward C's writes upward or
  reveal C to A (p2p, rule 5) — note that the corrected rule _legitimizes_ upward
  forwarding on Write edges, so the A-side defence becomes the boundary: A's apply
  layer can quarantine entries from unexpected authors (per-space author allowlist =
  A's known direct grantees) and alert; C never connects to A, so C's identity is
  not revealed at the transport layer. Residual: content-level correlation by a
  hostile B is unstoppable.
- **Upward-hop attribution.** The republish MUST be authored by B's per-space
  author, never carrying C's author signature: a foreign author key in A's
  namespace is itself third-party evidence and would break rule 1. Consequence:
  provenance for audit lives only in B-local `DownstreamWriteApplied` /
  `UpstreamWriteRepublished` events. If the owner ever wants upstream-visible
  downstream attribution, that is an explicit relaxation of rule 1 — default is to
  hide.
- **Write-grantee revocation needs namespace rotation (iroh property).** A leaked
  namespace secret cannot be revoked — true for B holding A's `Write` and for any
  `N_B` in Candidate D. Mitigation in A: rotate the space's namespace when a Write
  grantee is revoked (existing ops story to be written); downstream edges need no
  rotation because they are app-level.
- **iroh traffic metadata.** A observes only its own connections; C↔B traffic is
  invisible to A at the app layer. UNVERIGIFIED at the relay/network layer (not
  audited: what a relay operator or A in a relay role can infer) — out of scope,
  listed as residual.

### Product Risks

- Capability freedom (rule 2) can surprise users of the current ceiling ("read
  joiner can only pass read on"). Mitigation: UI copy + explicit `edgeCapability`
  on invite creation; default stays Read.
- Upward propagation surprises ("my downstream write appeared at the owner"). With
  B→A `Write` this is now intended behavior; mitigate with UI copy on the
  B→C invite ("writes flow up to the owner while your upstream grant is write").
- Regression on existing join/re-share flows pinned by `three_peer_transitivity.rs`
  — those tests must keep passing unchanged.

### Knowledge Gaps

- Does the owner want downstream writes visible to OTHER downstream peers of the
  same B (C and D both below B)? **ANSWERED 2026-11-19: yes — one shared lane.**
  A change by one downstream writer is part of the Space the other writers and
  readers get; there are no private lanes per writer. Rule 2's "like B's own local
  changes" reads the same way, and fan-out peers' writes reach A too when B→A is
  Write.
- Interaction with wildcard grants during re-share — ANSWERED 2026-11-04 (open
  question 2): wildcards are retired (#306), so a wildcard is never a "direct
  path" for the visibility exception.
- `announce_trust_to_peer` sender is unwired (grep-verified): when wired, its
  payload must stay pair-scoped — currently it is (`build_announcement_for_peer`),
  but there is no test pinning that.

### Open Questions

1. (Write domain / upward propagation) — **ANSWERED by the owner 2026-10-25**
   (task task): upward propagation is governed by B→A's capability —
   `Write` ⇒ C's downstream writes propagate up to A via B (republished as B's
   per-space author); `Read` ⇒ they stay at B. The old "downstream-origin writes
   NEVER travel upward" default is withdrawn. Incorporated into the write-domain
   design, Candidate A/D descriptions, AUTH-007 + new AUTH-012 and AC 8.
2. (Visibility exceptions) Are wildcard grants "direct paths" for the exception in
   rule 1? — **ANSWERED by the owner 2026-11-04: No — Option 2.** Wildcards are
   retired outright (#306), so a wildcard can never be a direct path; visibility
   rests only on a grant that names the Space. Recorded as `specs/authorization.md`
   AUTH-031 (the definition, marked **Not met**) and TRUST-005 (one Space per
   grant).
3. (Cap default) Should `create_invite`'s new capability default remain Read for
   backward compatibility? Recommended: yes.

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen (Candidate A, re-affirmed against Candidate D)
- [x] Open questions resolved or explicitly deferred — 1 resolved by owner (upward
      rule, 2026-10-25); 2 resolved by owner 2026-11-04 ("No — Option 2", wildcards
      retired in #306); 3 answered as recommended (Read default) and implemented in
      #313

## Unverified Claims (honesty markers)

- "iroh-docs never exchanges third-party peer addresses" — NOT exhaustively
  audited; grep of `iroh-docs-0.99.1/src/net/` found no peer-hint exchange, but this
  is absence-of-evidence, not proof.
- Relay-level metadata leakage — not audited (out of scope).
- Whether `three_peer_transitivity.rs` passes on the wt70 branch — read, not run
  (its assertions are cited as written).
- Candidate D's "free conflict/replication semantics inside `N_B`" and Candidate
  A's "app-side apply must implement conflict semantics" — inferred from
  iroh-docs sync/entry semantics reading, not exercised in code.
- Whether iroh accepts a re-inserted entry signed by a foreign author under a
  namespace the inserter controls (relevant only to D's verbatim-forward variant) —
  read at `validate_entry` level, not run.
