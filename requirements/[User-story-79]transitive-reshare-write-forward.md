# User Story 79: Transitive Re-Share Write Forward (Candidate A)

## Status

State: Draft
Readiness: DESIGN UNDECIDED — the owner wants more comparisons before choosing the write model (native iroh-blobs vs app-level write; variants W1/W2/W3; Candidate A vs D). The spec patch (AUTH-003..AUTH-013) is a PROPOSAL only; the design is not fixed. Do NOT implement until the owner decides after the detailed performance + security comparison.
SPDD classification: full (permission/sync logic across modules; spec statements land in the same PR as the code).
Related: CONFORM-001 / CONFORM-002 (`specs/conformance-audit.md` § Findings Log), Story 70 (three-peer harness `packages/backend/tests/three_peer_transitivity.rs`), Story 71 (`SafeRelativePath`), Story 68 (`/// Spec:` traceability), Story 18 (Directional Trust Model).

## Story

As a peer that joined a shared space through an invite (a joiner), I want to re-share that space onward with an edge capability of my choosing — including write — and have my downstream peer's writes materialize on me as my own local changes, so that I can run a working sub-tree of collaborators without ever handing out the space's namespace secret and without the upstream owner learning about my downstream participants.

## Problem

- **Re-share exists but is undespecified.** `specs/authorization.md` never states whether a joiner may re-share (CONFORM-001) or whether revocation cascades (CONFORM-002); the behavior is pinned only by Story 70 tests.
- **The minting ceiling is namespace-secret possession.** `share_service::issue_ticket` (`packages/backend/src/services/share_service.rs:1090`) maps `mode` to `ShareMode::Write` and calls `doc.share(...)`; iroh-docs `doc_share` → `export_secret_key` → `capability.secret_key()` errors `ReadOnly` for read replicas. So a joiner can never pass write on: `create_invite` hardcodes `"Read"` (`packages/backend/src/services/invite_service.rs:39`) and `issue_ticket(..., "Write")` errors for joiners (`three_peer_transitivity.rs::access_through_read_joiner_never_exceeds_read`). Owner decision 2 requires exactly this: B grants C `Write` while B holds only `Read`.
- **There is no downstream write path at all.** A Read join starts read-sync only (`share_service::setup_root_path` / `join_pipeline`), and `fs/watcher.rs::ingest_file` publishes only local changes (`doc.set_bytes(ctx.author, ...)`, `packages/backend/src/fs/watcher.rs:238`).
- **The upward rule is unenforced anywhere.** iroh-docs `insert_remote_entry` / `validate_entry` verify namespace + signature + timestamp only — no capability, direction or provenance check on replicated entries. The Read-side boundary is structural (`Replica::insert` errors `ReadOnly` without the namespace secret), but the Write-side republish is new behavior.
- **Revocation is node-local** (`peer_service::revoke_peer`, `enforce_authorization_once`) — non-cascading in practice, silent in the spec (CONFORM-002).

## Desired Outcome

- **Re-share capability is an app-level `EdgeCapability {Read, Write}` per edge** (`ReshareEdge`), decoupled from the iroh namespace capability: B grants C `Write` while B holds only `Read`, and no namespace secret crosses a re-share boundary (every re-share ticket is read-mode at the transport layer).
- **New write-forward surface.** `packages/backend/src/protocol/reshare_write.rs` (ALPN `/kinhive/reshare-write/1`) carries bounded downstream write ops (`{spaceId, relPath, op: put|delete, meta}`); `packages/backend/src/services/reshare_service.rs` grants and applies them with a per-edge provenance author (`create_reshare_edge`, `apply_downstream_write`, `propagate_upstream_write`); `packages/backend/src/domain/edge_reducer.rs` event-sources `EdgeEvent::{EdgeCreated, EdgeCapabilityUpdated, EdgeRevoked, DownstreamWriteApplied, UpstreamWriteRepublished}` on `edge:*` streams.
- **Downstream writes land on B as B's own local changes** (mirror + `mirror_state` provenance), and upward travel is governed by B→A's capability: `Write` ⇒ B republishes into the shared namespace as B's per-space author (`share_service::resolve_space_author`), never carrying C's provenance; `Read` ⇒ the change stays in B's downstream write domain with no upward path at all (structural `ReadOnly`, no side channel).
- **`create_invite` / `issue_ticket` gain an `edge_capability` parameter** defaulting to `Read` (backward compatible); the transport ticket stays read-mode regardless, so the existing capability-ceiling tests pass unchanged.
- **Privacy per hop holds by construction.** `/api/peers`, `/api/sharePeers` and trust views stay own-grant-only (`projection_cache::list_projected_peers_with_grants`); A never learns B→C; A knows C exactly when A granted C a direct grant on the space (specific or wildcard `space_id:*`) or C disclosed itself via `can_discover`.
- **Spec codified.** `specs/authorization.md` carries AUTH-003..AUTH-013, each bound to a test; `specs/conformance-audit.md` CONFORM-001/002 are marked RESOLVED with the resolving test names.

## Migration Plan

1. Land the proposed spec patch (`specs-authorization-proposed.patch` — new § "Transitive Re-Share and Privacy", AUTH-008 in § "Peer Revocation") in the same PR as the code (living-docs rule); mark CONFORM-001/002 RESOLVED there.
2. `domain/edge_reducer.rs` + `edge:*` streams, event-sourced like `trust_reducer.rs` (no schema migration — projections start empty).
3. `services/reshare_service.rs`: `create_reshare_edge` (per-edge provenance author; `propagates_upstream` is DERIVED from this node's own upstream edge/ownership — never a stored knob), `apply_downstream_write` (Story 71 `SafeRelativePath` rules), `propagate_upstream_write` (gate: upstream grants `Write`; author = this node's per-space author; `InsertError::ReadOnly` → log + drop, never a side channel).
4. `protocol/reshare_write.rs`: accept path deny-by-default (AUTH-010), payload bound like `content_announce.rs`'s `MAX_PAYLOAD_BYTES`, ops handed to `apply_downstream_write`.
5. Plumb `edge_capability` through `handlers/invites.rs` → `create_invite` / `issue_ticket` (default `Read`); `join_pipeline::record_peer_grants` records the edge's provenance author.
6. Feature gate `RESHARE_WRITE=0` restores invite-only-Read behavior; rollback = config off + redeploy or revert PR (spec statements travel with the code).
7. Separate follow-up (not this story): namespace rotation when a Write grantee is revoked.

## Verification

- `cargo nextest run --manifest-path packages/backend/Cargo.toml` with the new `packages/backend/tests/reshare_privacy.rs` (Story 70 harness `tests/common/support.rs`, same style as `three_peer_transitivity.rs`): B grants C `Write` though B holds `Read`; C's writes reach B and not A when B→A is `Read`; C's writes reach A via B when B→A is `Write` (entry author = B's per-space author, never C's); revoking B leaves B→C's domain alive across restarts; no A-namespace-secret ever leaves A (every re-share ticket read-mode, at every hop).
- The existing `three_peer_transitivity.rs` pins pass UNCHANGED: `read_joiner_re_share_outcome_is_pinned`, `access_through_read_joiner_never_exceeds_read`, `revoking_the_middle_peer_does_not_cascade_to_third_peer`.
- `bash scripts/check-spec-links.sh` + `bash scripts/check-spec-ids.sh`: every new test carries `/// Spec: specs/authorization.md § "Transitive Re-Share and Privacy"` (AUTH-008 tests link § "Peer Revocation"); AUTH-003..AUTH-013 present, no orphans.
- `cargo fmt --manifest-path packages/backend/Cargo.toml --all --check`; `cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`.
- Regression: `multi_source_download` tests keep racing both providers (`filter_trusted_providers` unchanged).

## Risks

- **Convergence/availability.** B is the write-domain convergence point; while B is offline, downstream writes are unavailable downstream. The upstream republish lands them on A when B→A is `Write` (upstream side mitigated); downstream-side unavailability is a product decision (out of scope here).
- **Hostile intermediate B** (every peer can become an enemy). B can forward C's writes upward on a `Write` edge or attempt to reveal C. The republish is B-authored, so no C signature is revealed; A may additionally quarantine entries from unexpected authors (allowlist = A's known direct grantees) — advisory, not an AC. Content-level correlation by a hostile B is residual and unstoppable.
- **Upward-hop content exposure.** On a `Write` edge, downstream _content_ reaches A — identity privacy stays intact; inherent in the owner's rule.
- **Write-grantee revocation needs namespace rotation** (iroh property: a leaked secret is only rotated away) — unchanged by this story, tracked as the follow-up ops story.
- **UX surprise** ("my downstream write appeared at the owner") — intended on `Write` edges; UI copy is Web UI work (out of scope).

## Out of Scope

- Transport/relay traffic-analysis defence (residual risk only).
- Changing `can_discover` semantics (stays self-disclosure) and any third-party peer-list sharing.
- Web UI work, performance benchmarking, cross-OS path policy (Story 71 owns the rules; this story only reuses `SafeRelativePath`).
- Candidate D (B-owned namespace `N_B`) and its namespace lifecycle / rotation plumbing.
- Namespace rotation on Write-grantee revocation (follow-up ops story).

## Acceptance Criteria

1. **Given** B holds `Read` on S from A
   **When** B creates an invite for C with `edgeCapability: Write`
   **Then** the invite is issued with no ownership check, names only B as source node, and C obtains a write edge toward B even though B holds only `Read`; A's `/api/peers` and `/api/sharePeers` do not change. (AUTH-003, AUTH-006)

2. **Given** B's edge to A is `Read` (or absent)
   **When** C sends a write op over the write-forward ALPN
   **Then** it materializes on B as a B-local change recorded with the edge's provenance author, and A's replica is unchanged — no `file:`/`meta:` entry from the downstream domain enters the shared namespace and no app-level side channel carries one upward. (AUTH-007)

3. **Given** B's edge to A is `Write`
   **When** a downstream-origin write is applied on B
   **Then** B republishes it into the shared namespace authored by B's per-space author, never carrying C's provenance, and A sees a B-authored entry only. (AUTH-012)

4. **Given** a chain A→B→C(→D)
   **When** A revokes B
   **Then** B→C (and C→D) survive on all nodes and across restarts — revocation never cascades downstream. (AUTH-008, AUTH-009)

5. **Given** any re-share chain
   **When** an invite/ticket is minted at any hop, including by a peer that holds `Write` upstream
   **Then** it is read-mode at the transport layer and the namespace secret never crosses a re-share boundary. (AUTH-006)

6. **Given** a chain A→B→C→D
   **When** each node lists peers/shares
   **Then** every view reflects only that node's own grants and trust pairs; A knows C exactly when A granted C a direct grant on the space (a specific grant or a wildcard `space_id:*` — an ordinary direct grant of broader scope), and never via B. (AUTH-004, AUTH-005, AUTH-011)

7. **Given** a write-forward request without an active `Write` edge toward us (or a store error during the edge lookup)
   **When** it arrives
   **Then** it is denied before any disk write. (AUTH-010)

8. **Given** `create_invite` / `issue_ticket` called without an explicit edge capability
   **When** an invite is created
   **Then** the edge capability is `Read`, and all existing `three_peer_transitivity.rs` scenarios pass unchanged. (AUTH-013)

9. **Given** the implemented statements
   **When** the living docs are checked
   **Then** AUTH-003..AUTH-013 each name a bound test carrying the matching `/// Spec:` link, and `check-spec-links` / `check-spec-ids.sh` report no orphans.
