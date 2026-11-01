## 2026-10-25 — test(backend): add Spec: traceability links to blob_auth_security and claim_security

- Scope: packages/backend/tests/blob_auth_security.rs, packages/backend/tests/claim_security.rs
- Why lightweight: Story 92 traceability — comment-only `/// Spec:` annotations binding the two test files (SEC-005 blob auth, remote claim enforcement) to specs/authorization.md sections. No behavior change.
- Risk check: `scripts/check-spec-links.sh` now reports all files linked (9 + 4 links); `cargo check --tests` clean; the annotated tests are unchanged.
