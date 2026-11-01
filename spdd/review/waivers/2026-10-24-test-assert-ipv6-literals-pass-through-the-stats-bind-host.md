## 2026-10-24 — test: assert IPv6 literals pass through the stats bind host

- Scope: packages/backend/src/lib.rs (test module only)
- Why lightweight: Review follow-up on PR #29 — test-only assertion additions documenting that `stats_bind_host` is a bind-address passthrough (IPv6 literals honoured), answering the "is it IPv4-only?" question with executable truth. No behavior change.
- Risk check: Unit tests extended and green; the function is unchanged.
- Follow-up: none.
