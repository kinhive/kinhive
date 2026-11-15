## 2026-11-15 — docs(deploy): correct the live direct-path measurement method and record the gate

- Scope: `docs/10-deployment.md` § "Live direct-path gate", `specs/deployment-security.md`
  LIVEGATE-001, this entry.
- Why lightweight: docs-only correction of a measurement procedure that was wrong for the
  shipped topology, plus recording the result of running it. No code, compose file, API or
  rendered-output byte changes.
- Risk check: the old text told the operator to read the Iroh UDP counters without naming a
  chain. Measured on both deployed hosts: a per-source `ACCEPT` rule in `INPUT` reported
  `0 packets, 0 bytes` across a 250 MB direct transfer, because the published UDP port is
  DNATed in `nat/PREROUTING` and the traffic traverses `FORWARD`/`DOCKER-USER`. The same rules
  in `DOCKER-USER` reported the transfer. Following the old text on a healthy deployment would
  have read as relay-only and selected the host-networking fallback. The corrected text names
  the chain, states that one transfer only exercises the family the path uses, and gives the
  IPv4-forcing round. LIVEGATE-001 moves `Not met` → `Met` on the measured counters.
- Follow-up: none. The story's own card records the counters; the issue moves
  `state:partial` → `state:implemented` with `verify:live`.
