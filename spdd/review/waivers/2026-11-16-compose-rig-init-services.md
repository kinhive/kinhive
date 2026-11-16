## Compose-e2e rig test expects the per-peer init services

### Scope

`packages/web/src/deployment-topology.test.mts` — the `builds the dev flavor in the compose-e2e rig`
case. It now expects the two `peer-*-data-init` services the compose rig gained, and asserts
`target: runtime-dev` on the four services that build from a Dockerfile rather than on every block.

### Why lightweight

The test, not the behaviour, was wrong: `docker-compose.yml` grew a one-shot init service per peer
to hand the volume to the non-root backend uid, and the unit suite has been red on `main` since that
merge. No product logic, no API, no spec statement changes — CONTAINER-002 already says "all four
services" build the dev flavor.

### Risk check

The guarantee is preserved rather than weakened: the four building services are enumerated
explicitly, so a fifth service that builds without the dev target still fails the case, and the
service list still pins the rig's shape.

### Follow-up

None. A future rig service that builds from a Dockerfile is added to the expected list.
