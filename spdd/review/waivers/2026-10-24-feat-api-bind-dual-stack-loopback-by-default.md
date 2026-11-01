## 2026-10-24 — feat(api): bind dual-stack loopback by default

- Scope: packages/backend/src/lib.rs, specs/operator-auth.md, packages/backend/README.md, docker-compose.prod.yml
- Why lightweight: Review follow-up on PR #29 — `BACKEND_STATS_HOST` becomes a comma-separated bind-address list defaulting to `127.0.0.1,::1` (dual-stack loopback, two listeners, shared graceful shutdown), to encourage dual-stack deployments. Small, well-tested surface in one module; the Network Binding spec section is updated in the same change.
- Risk check: cargo fmt/clippy clean, full backend gate green (369/369) including the new bind-list tests.
- Follow-up: none.
