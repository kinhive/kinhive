# Spec: Endpoint Runtime

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Endpoint Construction

<!-- Informed by: [User-story-63] -->

The backend's Iroh endpoint (`packages/backend/src/startup.rs` `build_endpoint`) is built with the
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

- **IROH-001 (MUST).** Setting `IROH_BIND_PORT=<port>` pins the QUIC/UDP sockets to that
  port on all interfaces. Enforcing tests:
  `packages/backend/tests/iroh_bind_port.rs::pinned_bind_port_is_used_for_quic_sockets`,
  `packages/backend/src/startup.rs::tests::parse_bind_port_accepts_valid_port`. <!-- invariant: IROH-001 -->
- **IROH-002 (MUST).** Unset, invalid, or `0` values keep the ephemeral-port default,
  falling back silently in the `AppConfig::from_env` convention. Enforcing test:
  `packages/backend/src/startup.rs::tests::parse_bind_port_falls_back_to_ephemeral_default`. <!-- invariant: IROH-002 -->

Per-family semantics of the pin: the IPv4 `0.0.0.0:<port>` socket is required and startup
fails loudly if the port is unavailable (UNBOUND — no test covers the unavailable-port
failure); the IPv6 `[::]:<port>` socket is best-effort and hosts without IPv6 still start
(UNBOUND). The effective bind is logged at startup (UNBOUND).

Rationale: a node hosted behind static port forwarding (e.g. a VPS with shared public IPv4
and per-user forwarded ports) cannot be reached on an ephemeral port, so inbound direct QUIC
would degrade to NAT hole punching or DERP relay fallback. Pinning the port keeps the
forwarded mapping stable and lets peers connect directly.

## § Node Identity Persistence

<!-- Informed by: [User-story-64] -->

The node's Iroh `SecretKey` is its cryptographic identity (see `specs/authorization.md`
§ "Peer Identity via TLS").

- **IROH-003 (MUST).** The key is persisted at `<IROH_DATA_DIR>/secret.key` as exactly 32
  raw bytes with mode `0600`; on startup the backend loads it, or generates and persists one
  on first run, so the node id survives restarts and distinct data dirs hold distinct
  identities. Enforcing tests: `packages/backend/tests/node_identity.rs`
  (`node_identity_survives_restart`, `distinct_data_dirs_get_distinct_identities`),
  `packages/backend/src/startup.rs::tests` (`load_or_create_secret_key_persists_identity`,
  `load_or_create_secret_key_file_is_0600`, `load_or_create_secret_key_distinct_dirs_distinct_ids`). <!-- invariant: IROH-003 -->
- **IROH-004 (MUST).** A wrong-length key file is a startup error — never a silent
  regenerate (that would silently change the node identity). Enforcing test:
  `packages/backend/src/startup.rs::tests::load_or_create_secret_key_rejects_corrupt_file`. <!-- invariant: IROH-004 -->

The write is atomic (temp file + rename) (UNBOUND — no test asserts the write path).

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
   `Path::is_selected()`): a relay path reports `relay`, an IP path reports `direct`. <!-- invariant: CONNPATH-001 -->
2. **CONNPATH-002.** Without a live connection, `connectionPath` MUST fall back to the
   peer's `RemoteInfo` open addresses: a direct (IP) path reports `direct`, a relay-only
   set reports `relay`. <!-- invariant: CONNPATH-002 -->
3. **CONNPATH-003.** When neither a live connection nor an open address exists,
   `connectionPath` MUST report `unknown`. <!-- invariant: CONNPATH-003 -->

Rationale: `RemoteInfo` marks every open path `Active`, and both relay and direct paths are
commonly open at once (e.g. after hole punching completes), so address-only inference cannot
name the path that actually carries application data. iroh 1.4's path selection can: the
connection's selected path is the real transport. When only addresses are known, an open
direct path is preferred because path selection transmits over direct in preference to relay.

## § Custom ALPN Stream Timeouts

`/kinhive/entitlement-claim/1` (`packages/backend/src/protocol/entitlement_claim.rs`) and
`/kinhive/reshare-write/1` (`packages/backend/src/protocol/reshare_write.rs`) are single
request/response sub-protocols accepted outside the `AuthHook` whitelist so foreign joiners
and downstream writers can present application-level credentials.

- **IROH-005 (MUST).** Server-side `accept` handlers on `/kinhive/entitlement-claim/1` and
  `/kinhive/reshare-write/1` MUST bound stream opening (`accept_bi`), request reading
  (`read_to_end`) and response writing (`write_all`) by a stream I/O timeout (`10 s`, closing
  stalled connections with code `408`) and MUST bound post-reply close waiting by a short
  close-grace window (`2 s`, closing connections a peer keeps open afterwards), so idle or
  stalled peers cannot hold spawned router tasks and QUIC connection state alive indefinitely.
  Bound tests: `packages/backend/tests/alpn_timeouts.rs`
  (`entitlement_claim_closes_after_grace_when_peer_holds_connection_open`,
  `entitlement_claim_aborts_connection_that_never_opens_a_stream`,
  `reshare_write_aborts_stalled_incomplete_request_stream`). <!-- invariant: IROH-005 -->
