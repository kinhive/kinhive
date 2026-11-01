## 2026-10-26 — Story 67: upgrade iroh family to 1.4.x

- Scope: packages/backend/Cargo.toml, packages/backend/src/auth.rs, packages/backend/src/handlers/peer_api.rs, packages/backend/tests/api_peers.rs, specs/endpoint-runtime.md
- Why lightweight: Version bump (iroh 1.0.0-rc.0 -> 1.4.1, iroh-docs 0.99.0 -> 0.101.0, iroh-blobs 0.101.0 -> 0.103.1, iroh-gossip 0.99.0 -> 0.101.0) plus API breakage fixes (auth, peer_api, tests). No new business logic — adapts existing code to the upgraded iroh API surface and updates the endpoint-runtime spec.
- Risk check: cargo check --tests clean; full pnpm test:backend gate to be run before push.
- Follow-up: confirm connectionPath now reports real values on the 1.4.x API.
