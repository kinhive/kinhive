# Analysis: Re-Share Write Forward (W1) for Story 79

GGQPA-028-202611042300; Stage: Story 79 rework (Q3 = A, W1 special case).

Inputs: the owner's five answers on issue #193 (2026-11-04), the W1 design in
`GGQPA-XXX-202610251439-[Analysis]-story79-revocable-write-model-redesign.md`,
and the candidate comparison in
`GGQPA-XXX-202610251130-[Analysis]-transitive-reshare-privacy.md`. Those two
analyses were written against a tree at `3958b54` (iroh-docs 0.99); every fact
below was re-verified on the current default branch.

## §1 Verified facts on `main`

- F1 **The invite path is read-only end to end.** `create_invite` calls
  `share_service::issue_ticket(state, space_id, "Read", …)`
  (`packages/backend/src/services/invite_service.rs`), and `redeem_invite`
  rebuilds a `DocTicket` with `Capability::Read` regardless of the invite's
  contents. A joiner therefore never holds a namespace secret.
- F2 **`issue_ticket(.., "Write")` is the secret export.** It maps the mode to
  `ShareMode::Write` and calls `doc.share(...)`
  (`packages/backend/src/services/share_service.rs`), which errors `ReadOnly`
  for a replica the node joined read-only. It remains the only way a node
  obtains write access to a Space it does not own (used by tests and any future
  owner grant), so it is untouched here.
- F3 **The per-space author is the local write identity.** `space_authors` has a
  row for a Space owner (`create_share`) and for a write joiner
  (`join_pipeline::setup_root_path` only creates one for `ShareCapability::Write`);
  a read-only joiner has none, and `resolve_space_author` errors for it. That
  makes author presence an exact, already-maintained gate for "may publish".
- F4 **`start_bidirectional_sync` also records the mirror root**
  (`upsert_read_mirror_root`), so `get_read_mirror_root` answers for read and
  write joins alike — one root lookup serves both.
- F5 **Edges can be event-sourced without a schema migration.**
  `SqliteTicketStore::list_stream_ids("trust:%")` + `load_stream` is the
  existing projection pattern (`store/projection_cache.rs`); `domain/events.rs`
  maps a domain enum to `stream_id`/`event_type` and `emit_strict` appends.
- F6 **A claim already learns the claiming node id.** `EntitlementClaimHandler`
  binds `grantee_node_id` under a per-ticket lock
  (`protocol/entitlement_claim.rs`), which is the only place a downstream peer's
  identity becomes known to the inviter.
- F7 **AUTH-003..AUTH-013 are taken.** `specs/authorization.md` uses that range
  for blob-level authorization and entitlement-claim rules (highest existing id
  on `main` was AUTH-021), so the pre-W1 acceptance criteria's numbering could
  not be reused; the new statements are AUTH-022..AUTH-030.

## §2 What shipped

1. `domain/edge_reducer.rs` — `EdgeCapability {Read, Write}`,
   `ReshareEdge {edge_id, space_id, capability, provenance_author,
entitlement_id, grantee_node_id, active}`, the `EdgeEvent` family and a pure
   reducer. `edge:*` streams, revocation recorded (never deleted).
2. `store/edge_projection.rs` — folds the `edge:*` log on demand into
   `EdgeState`; `write_edge_toward(space, grantee)` is the admission lookup and
   `edge_for_entitlement` is the claim-time lookup.
3. `services/reshare_service.rs` — `offer_reshare_edge` (records the offer with
   a provenance author: the Space's per-space author when the node has one, a
   fresh author otherwise), `revoke_reshare_edge`, `apply_downstream_write`
   (Story 71 `SafeRelativePath`, root from mirror state, content by hash from
   the local store or the sender, mirror-state entry, `DownstreamWriteApplied`),
   `propagate_upstream_write` / `propagate_upstream_delete` (gated by the
   per-space author; publishes with that author and registers the blobs).
4. `protocol/reshare_write.rs` — `/kinhive/reshare-write/1`, 256 KiB payload
   bound, admission from the QUIC/TLS peer id, denial before any disk write,
   fail-closed on a projection read error.
5. Invite plumbing — `InviteCreateInput.edgeCapability`, the invite string's
   `edge_capability`, `InviteCreateResponse.edgeCapability`, and the claim
   handler binding the offered edge to the claimant in the same event batch.
6. `specs/authorization.md` § "Transitive Re-Share Write Forward"
   (AUTH-022..AUTH-030, each with a bound test) and AUTH-016 restated with the
   settled non-cascade decision; CONFORM-001/002 marked RESOLVED.

## §3 Deviations from the 2026-10-25 analyses, and why

- **AUTH ids 022..030 instead of 003..013.** F7: the older numbering collides
  with shipped statements. The analyses' provisional "AUTH-013/014/015" for the
  write model collide too.
- **Offer → bind instead of one `create_reshare_edge`.** The grantee's node id
  does not exist at invite time; the claim is where it becomes known (F6). The
  edge is offered against the entitlement and bound on claim, in the claim's own
  event batch so a granted power is never recorded without its claim.
- **No `RESHARE_WRITE` feature flag.** The channel is deny-by-default and the
  invite default is Read, so the rollback lever is the invite API and the PR
  revert; a flag would add a second code path with no user-visible state.
- **Operational fold instead of a projection table.** Edges are few and the
  lookup is one stream scan per op; a projection table is a later optimisation,
  not a correctness need.
- **Deletes propagate too.** The op set includes `delete`, so leaving it local
  while `put` travels would make the upward rule depend on the op kind; both now
  go through the same per-space-author gate.

## §4 Residual gaps (deliberately out of scope)

- Per-space blob-auth lookup tightening is #295.
- Wildcard trust-grant removal is a separate story; this story does not build on
  wildcards (AUTH-029 states direct grants only).
- No owner API lists or revokes edges yet: `revoke_reshare_edge` is the service
  path, exercised by a test. A UI/route for it needs its own card.
- Namespace rotation for a pre-existing secret-based write grantee is unchanged
  by this work (F2).
- While the re-sharer is offline its downstream writes are unavailable — the
  availability trade-off of the model, not a defect of this implementation.

## §5 Verification (measured on this branch)

- `packages/backend/tests/reshare_write_forward.rs`: 9/9 pass (five of them
  three-node scenarios; the whole file runs in ~5 s).
- `packages/backend/tests/three_peer_transitivity.rs`: 5/5 pass unchanged.
- `cargo clippy --tests -- -D warnings`, `cargo fmt --all --check`,
  `check-spec-links.sh` (128 ids, 0 findings) all clean.
