## 2026-11-18 — fix(backend): resolve hostnames and IPv6 in health-probe

- Scope: `packages/backend/src/bin/health-probe.rs` (replace `addr.parse::<SocketAddr>().expect(...)`
  with `ToSocketAddrs` resolution, IPv6 bracket handling, bounded 2s total connect budget, clean
  exit `1` on invalid inputs or connection failure, and unit tests),
  `spdd/review/waivers/2026-11-18-health-probe-ipv6-hostname.md`.
- Why lightweight: single-binary root-cause bugfix preventing a panic when `HEALTH_PROBE_HOST` is a
  hostname (for example `localhost` or a Compose service alias), an unbracketed IPv6 literal (for
  example `::1`), or an empty string, and rejecting invalid non-empty `BACKEND_STATS_PORT` values
  cleanly instead of falling back silently. No API, wire protocol, database schema, or `OPAUTH-001`
  TCP-only probing contract changes.
- Risk check: preserves `HEALTH_PROBE_HOST` (default `127.0.0.1`), `BACKEND_STATS_PORT` (default
  `46815`), the 2s total connect budget within Docker's 3s healthcheck timeout, `std`-only binary
  dependencies, and the `0`/`1` exit contract; verified with `cargo fmt`, `cargo clippy`, and
  `health-probe` unit tests.
- Follow-up: none.
