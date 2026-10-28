# User Story 91: Peer-side policy for propagated destructive operations (opt-out)

## Status

State: Deferred
Readiness: Analysis-only, low priority (owner request, 2026-10-28, PR #73 comment). No
implementation is planned here — the deliverable is a broader analysis to think through the
approach before any card is promoted.

## Story

As a peer operator in a multi-peer space, I want to choose whether my peer applies destructive
operations propagated from other peers — removals, purges, and similar — so that a remote
action can never destroy local data or local join state without my consent.

## Problem

Story 86 makes share purge propagate (owner purge reaching joiners as a tombstone/unjoin), and
Story 85/PR #72 keep live sync running for existing shares. Both increase how much remote
peers can cause to happen on this peer, and neither gives the receiving peer a say:

- Propagated destructive operations (purge tombstones, removals, revocation-driven teardown,
  blob deletion) are applied wherever they arrive; there is no per-peer policy to decline them.
- The trust model is per-space and entitlement-scoped (Story 18, Story 33) but covers who may
  sync/share what — not whether a destructive action is honoured locally.
- A compromised or mistaken peer with standing rights could destroy data on peers that still
  want it. The counter-measure requested by the owner: a peer must be able to choose not to
  apply propagated removals, or more broadly propagated destructive operations.

## Scope of this card (analysis deliverable only)

A broader analysis document (in `spdd/analysis/`) that thinks through the approach:

1. **Taxonomy of destructive operations** that can reach a peer from another peer today or
   under planned stories: share purge tombstones (Story 86), `shareRemove`/disable, grant and
   ticket revocation teardown (Story 24), entitlement expiry enforcement (Story 9), blob/data
   deletion, and anything else the event ingestion or mirror loop applies on remote behalf.
2. **Where propagation is applied** (event ingestion, mirror loop, startup re-materialization)
   and therefore where a decline decision can realistically be enforced.
3. **Consent models to compare, with trade-offs** — at least these directions:
   - per-space policy knob (allow / ask / deny destructive ops from peers),
   - per-operation-class opt-out (decline removals but keep, say, metadata updates),
   - confirm-on-apply with a quarantine/hold queue instead of immediate apply,
   - "decline but keep local copy" semantics (unjoin locally without deleting local data),
   - capability/entitlement-scoped destructive rights on the sender side (Story 13, Story 33).
4. **Interaction analysis** with Story 17 (backup space model), Story 18/33 (trust scopes),
   Story 24 (disconnect on revocation), Story 32 (space invites), and Story 86 (purge
   semantics) — including divergence risks when peers disagree on whether a share exists.
5. **A recommendation** (or an explicit list of open decisions) recorded in `specs/` terms so a
   follow-up card can be written if the analysis says the feature is worth building.

## Desired Outcome

- A written analysis covering the five items above, owned when someone picks this up.
- Story 86's open design decision (owner purge propagation to joiners) can then be decided
  with the peer-side counter-measure already on the table, instead of under pressure later.

## Risks

- **Policy complexity.** A consent model layered over an already per-space trust model can
  become unexplainable; the analysis must argue for the smallest workable knob.
- **Divergence between peers.** Declining propagated removals leaves peers disagreeing on
  share existence — the analysis must spell out what the UI and sync layers do in that state.
- **False safety.** An opt-out that only filters one propagation path (e.g. tombstones but not
  startup re-materialization or revocation teardown) is not a counter-measure; the taxonomy in
  item 1 exists to prevent that.

## Out of Scope

- Any implementation or code change — this card produces analysis only.
- Story 86 implementation (purge semantics themselves), which proceeds independently; this
  card is the peer-side counter-measure asked for alongside it.
- Sender-side authorization redesign beyond noting its interaction (Story 13/33).

## Acceptance Criteria

- [ ] Given this card, When the analysis is written, Then it contains the taxonomy of
      propagated destructive operations and where they are applied.
- [ ] Given the analysis, When consent models are compared, Then at least two alternatives carry
      explicit trade-offs and one recommendation (or a named open decision) is recorded.
- [ ] Given the analysis, When it references Story 86, Then the owner purge propagation decision
      is covered from the receiving peer's perspective.
- [ ] Given the analysis is accepted, When a follow-up card is warranted, Then it is written as
      a normal story with implementation scope — otherwise this card is archived as analyzed.
