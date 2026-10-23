# Spec: Endpoint Runtime

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Endpoint Construction

<!-- Informed by: [User-story-63] -->

The backend's Iroh endpoint (`packages/backend/src/lib.rs` `build_endpoint`) is built with the
`presets::N0` preset: n0 DNS/pkarr discovery plus relay fallback. By default the endpoint binds
wildcard IP sockets — an IPv4 socket on `0.0.0.0` and an IPv6 socket on `[::]` — both on
ephemeral ports chosen by the OS at startup.

## § UDP Bind Port Pinning

<!-- Informed by: [User-story-63] -->

Setting `IROH_BIND_PORT=<port>` pins the QUIC/UDP sockets to that port on all interfaces:

- IPv4 `0.0.0.0:<port>` — required; startup fails loudly if the port is unavailable.
- IPv6 `[::]:<port>` — best-effort; hosts without IPv6 still start.

Unset, invalid, or `0` values keep the ephemeral-port default. Invalid values fall back
silently, matching the `AppConfig::from_env` convention. The effective bind is logged at
startup.

Rationale: a node hosted behind static port forwarding (e.g. a VPS with shared public IPv4
and per-user forwarded ports) cannot be reached on an ephemeral port, so inbound direct QUIC
would degrade to NAT hole punching or DERP relay fallback. Pinning the port keeps the
forwarded mapping stable and lets peers connect directly.
