# User Story 96: Configurable iroh relay (self-hosted relay support)

## Status

State: Draft
Readiness: Outline only — needs owner prioritization, then a design pass on startup validation and the residual n0 discovery dependency (see Open Questions).
Origin: Proposed 2026-10-29 from a cross-project comparison (Chorrent, ringdrop) against Kinhive; Draft — awaiting owner prioritization.

## Story

As an operator running Kinhive on my own hosts,
I want to point the backend at a relay I run myself,
so that relay-fallback traffic does not have to transit third-party infrastructure.

## Problem

- The endpoint is built with iroh `presets::N0` (`specs/endpoint-runtime.md`): n0 DNS/pkarr
  discovery plus relay fallback, and the relay set is n0's production relay infrastructure.
- `packages/backend/src/config.rs` has no relay configuration knob. An operator cannot run their
  own relay, and cannot turn relay fallback off.
- When two peers cannot reach each other directly, relayed traffic (end-to-end encrypted by QUIC,
  but still routed and observable as metadata) passes through n0's relays.
- Story 67 (iroh family upgrade to 1.4.x) lists "Self-hosted relays or disabling n0 relay
  fallback" under Out of Scope. This card picks up that deliberately deferred item.

Origin idea: ringdrop lets operators set their own relay through a `relay_url` entry in its
`config.json`, and fails hard when that relay is invalid or unreachable.

## Approach (outline)

1. **One config knob, `IROH_RELAY_URL`**, read in `packages/backend/src/config.rs`.
   - Unset: today's behavior, unchanged (`presets::N0` relay set).
   - Set: the endpoint uses the configured relay instead of the n0 relay set.
2. **Fail loudly.** An unparseable or unreachable relay fails startup with a clear error. The
   backend never falls back silently to n0 relays when the operator asked for their own.
3. **Discovery is unchanged in the first cut.** n0 DNS/pkarr discovery stays as it is, so a
   residual n0 dependency remains (see Open Questions).
4. **Docs.** Add the knob to the environment tables in `README.md` and `README.pl.md`, and
   describe both modes in `specs/endpoint-runtime.md`.

```mermaid
flowchart TD
    Start[Backend startup] --> Read[Read IROH_RELAY_URL in config.rs]
    Read -->|unset| N0[Build endpoint with presets N0 relay set]
    Read -->|set| Parse{Valid relay URL}
    Parse -->|no| FailParse[Exit with clear config error]
    Parse -->|yes| Probe{Relay reachable}
    Probe -->|no| FailReach[Exit with clear relay error]
    Probe -->|yes| Own[Build endpoint with operator relay]
    N0 --> Run[Endpoint running]
    Own --> Run
```

## Acceptance Criteria

- [ ] Given `IROH_RELAY_URL` is unset, When the backend starts, Then the endpoint uses the `presets::N0` relay set exactly as today (no behavior change).
- [ ] Given `IROH_RELAY_URL` is set to a valid, reachable relay, When the backend starts, Then the endpoint's home relay is that relay and no n0 relay is used for relaying.
- [ ] Given `IROH_RELAY_URL` is set to an invalid value, When the backend starts, Then startup fails with an error that names the variable and the reason.
- [ ] Given `IROH_RELAY_URL` points to an unreachable relay, When the backend starts, Then startup fails with a clear error instead of falling back to n0 relays.
- [ ] Config unit tests cover the unset, set, and invalid cases.
- [ ] A live-gate recipe (host-a ↔ host-b, direct path blocked) shows `GET /api/peers` reporting `connectionPath` = `relay` while traffic flows through the operator's relay.
- [ ] The knob is documented in the environment tables of `README.md` and `README.pl.md` and in `specs/endpoint-runtime.md`.

## Dependencies

- Story 67 (iroh family upgrade to 1.4.x) — the endpoint construction this card extends.
- `specs/endpoint-runtime.md` — must be updated in the same change (observable behavior).

## Risks

| Risk                                                               | Mitigation                                                              |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------- |
| Changing default behavior by accident                              | Unset keeps `presets::N0` exactly; a regression test asserts it.        |
| Startup reachability probe is flaky (relay briefly down at boot)   | Decide between hard fail and bounded retry-then-fail (Open Question 3). |
| Operator relay becomes a single point of failure for relayed paths | Documented as an operator trade-off; direct paths are unaffected.       |

## Open Questions

1. **Residual n0 dependency for discovery.** With only the relay replaced, n0 DNS/pkarr discovery
   still runs. Should a later step make discovery configurable too, or allow disabling it?
2. **Interop with peers that use n0 relays.** Can a peer on an operator relay still connect to a
   peer homed on an n0 relay (for example via the `relay_url` hint in `SpaceInvite.source_nodes`)?
   This is unverified for iroh 1.4.x and must be checked before the card is Defined.
3. **Strictness of "unreachable".** Is a one-shot probe at startup enough, or should the backend
   also surface a degraded state when the relay disappears at runtime?
4. **Disabling relay fallback entirely.** Story 67 grouped "disabling n0 relay fallback" with
   self-hosting. Is a relay-off mode (direct only) in scope here, or a separate card?
5. **Multiple relays.** Is a single URL enough, or should the knob accept a list?

## References

- `specs/endpoint-runtime.md` — `presets::N0`, relay set, connection-path reporting
- `packages/backend/src/config.rs` — backend configuration (no relay knob today)
- `packages/backend/src/handlers/peer_api.rs` — `ConnectionPath` (`unknown` / `direct` / `relay`)
- `requirements/[User-story-67]upgrade-iroh-family-to-1-4-x.md` — Out of Scope entry
- `specs/ticket-lifecycle.md` — `SpaceInvite.source_nodes[].relay_url`
- ringdrop — `relay_url` in `config.json` (origin idea)
