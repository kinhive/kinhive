# Spec: Endpoint Runtime

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Endpoint Construction

<!-- Informed by: [User-story-63] -->

The backend's Iroh endpoint (`packages/backend/src/lib.rs` `build_endpoint`) is built with the
`presets::N0` preset: n0 DNS/pkarr discovery plus relay fallback. By default the endpoint binds
wildcard IP sockets — an IPv4 socket on `0.0.0.0` and an IPv6 socket on `[::]` — both on
ephemeral ports chosen by the OS at startup.

<!-- Informed by: [User-story-67] -->

Endpoint construction and identity semantics are unchanged by the iroh 1.4.x upgrade
(`presets::N0`, `.hooks()`, `.secret_key()` and the bind handling behave as specified here).
The `presets::N0` relay set is n0's production relay infrastructure (`*.relay.n0.iroh.link`);
runtime logs must never reference the `iroh-canary` relay set.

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

## § Node Identity Persistence

<!-- Informed by: [User-story-64] -->

The node's Iroh `SecretKey` is its cryptographic identity (see `specs/authorization.md`
§ "Peer Identity via TLS"). It is persisted at `<IROH_DATA_DIR>/secret.key` — exactly 32 raw
bytes, written atomically (temp file + rename) with mode `0600`. On startup the backend loads
it, or generates and persists one on first run. A wrong-length file is a startup error — never
a silent regenerate (that would silently change the node identity).

Consequences:

- The node id survives restarts and container recreation as long as the data dir survives.
- Losing `secret.key` means losing the node identity: tickets, entitlements and trust grants
  referencing the old id stop matching and must be re-issued.
- Upgrading a deployment from before this behavior yields ONE final identity change (the key
  file does not exist yet on first boot).

## § Connection Path Reporting

<!-- Informed by: [User-story-67] -->

The peers API (`GET /api/peers`, `GET /api/sharePeers`) reports `connectionPath` — the
transport that carries traffic to a peer. Classification precedence:

1. **CONNPATH-001.** When a live connection to the peer exists, `connectionPath` MUST
   reflect the connection's selected transmission path (iroh `Connection::paths()`,
   `Path::is_selected()`): a relay path reports `relay`, an IP path reports `direct`.
2. **CONNPATH-002.** Without a live connection, `connectionPath` MUST fall back to the
   peer's `RemoteInfo` open addresses: a direct (IP) path reports `direct`, a relay-only
   set reports `relay`.
3. **CONNPATH-003.** When neither a live connection nor an open address exists,
   `connectionPath` MUST report `unknown`.

Rationale: `RemoteInfo` marks every open path `Active`, and both relay and direct paths are
commonly open at once (e.g. after hole punching completes), so address-only inference cannot
name the path that actually carries application data. iroh 1.4's path selection can: the
connection's selected path is the real transport. When only addresses are known, an open
direct path is preferred because path selection transmits over direct in preference to relay.
