## 2026-11-24 — docs(agents): require jitter on every retry and backoff delay

- Scope: `.github/copilot-instructions.md`, `.github/instructions/backend.instructions.md`
- Why lightweight: docs-only guideline text; no production code or behaviour change
- Risk check: no executable surface; the rule matches the shipped reference implementation in `packages/web/src/client/utils/polling.mts` and the hardening card #581
- Follow-up: #581 applies the rule to the four backend delays and updates `specs/` where the bounded backoffs are described
