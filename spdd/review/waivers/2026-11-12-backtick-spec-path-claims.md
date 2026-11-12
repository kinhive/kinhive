## 2026-11-12 — docs(specs): wrap un-backticked repo and spec paths for path-rot and section gates

- **Author:** autonomous-maintenance-agent
- **Scope:** `specs/authorization.md`, `specs/ticket-lifecycle.md`.
- **Why lightweight:** Spec-only hygiene surfaced during the Story `#329` close-out (`#329#issuecomment-6823758734`). `scripts/check-spec-paths.sh` and `scripts/check-spec-links.sh` extract path and `§` section claims from Markdown code spans (`\`...\``); 15 inline references across `specs/authorization.md`and`specs/ticket-lifecycle.md` (`packages/backend/src/blob_auth.rs`, `packages/backend/tests/*.rs`, `specs/ticket-lifecycle.md`, `specs/authorization.md`) were written bare inside parentheses and bypassed both gates. Wrapping them in code spans puts all 15 claims under automated path-rot and section-heading verification.
- **Verification:** `pnpm format:check` and `pnpm check:spec-links`.
