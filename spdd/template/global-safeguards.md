# Global Safeguards

## Module Boundary Constraints

- Do NOT put sync lifecycle logic outside `src/sync/`
- Do NOT put filesystem logic outside `src/fs/`
- Do NOT put reconciliation logic outside `src/reconciler.rs`
- Do NOT put SQLite persistence outside dedicated store modules
- Do NOT blur handler↔service boundary (handlers = HTTP, services = business)

## Tooling Constraints

- Do NOT use npm or yarn — pnpm only
- Do NOT add Playwright `webServer` config
- Do NOT mix dev and test ports in any file
- Do NOT wait for `pnpm dev:*` commands to terminate (long-running servers)

## Code Quality Constraints

- Do NOT commit code with clippy warnings
- Do NOT commit code that fails `cargo fmt --check`
- Do NOT commit frontend code that fails prettier/eslint checks
- Do NOT skip tests — all verification checklists must pass

## Security Constraints

- OWASP Top 10 compliance
- Sanitize all user inputs at system boundaries
- Do NOT expose internal error details in API responses
- Do NOT log sensitive data (keys, tokens, credentials)

## Compatibility Constraints

- Preserve existing API endpoint behavior unless intentionally changing
- Preserve E2E test assumptions (port isolation, orchestration in spec file)
- Backward-compatible data migrations only
