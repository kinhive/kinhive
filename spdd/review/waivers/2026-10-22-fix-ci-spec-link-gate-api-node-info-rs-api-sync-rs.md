## 2026-10-22 — Fix CI spec-link gate (api_node_info.rs, api_sync.rs)

- Scope: packages/backend/tests/api_node_info.rs, packages/backend/tests/api_sync.rs
- Why lightweight: Adds the missing `/// Spec:` doc links to two backend test files so the `check-spec-links` CI step passes. Docs-only — no runtime or test-logic changes.
- Risk check: Only doc comments added directly above existing `#[tokio::test]` attributes; test bodies untouched. `bash scripts/check-spec-links.sh` now exits 0 (all 26 backend test files linked).
- Follow-up: None.
