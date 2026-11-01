## 2026-10-23 — style: drop history-narrating code comments in the claim fix

- Scope: packages/backend/src/protocol/entitlement_claim.rs, packages/backend/src/handlers/join_pipeline.rs
- Why lightweight: Comment-only cleanup per the maintainer's code-comment rule (no history narration, no redundant comments; git holds history). Zero behavior change.
- Risk check: Comments removed from two Rust files; the pre-commit unit-test and clippy gates re-verify the crate.
- Follow-up: none — the rule is recorded as a standing coding convention.
