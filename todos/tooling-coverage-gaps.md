# TODO: Close Tooling Coverage Gaps Across File Types

## Why
Current tooling is strong for TypeScript/JavaScript and Rust, but several file types are not consistently covered in IDE checks, git hooks, and CI.

## Findings
1. Ripple files (`*.ripple`): IDE support exists, but no CI/hook linter coverage.
2. YAML (`*.yml`, `*.yaml`): No workflow/config linting in hooks or CI.
3. Markdown (`*.md`): No markdown lint checks in hooks or CI.
4. TOML (`Cargo.toml`, etc.): No dedicated formatter/lint check.
5. Shell scripts (`.husky/*`): No shell lint/format checks.
6. Env/config sanity (`.env.*`): No validation for required keys/shape.

## Proposed Additions
1. YAML:
- Add `actionlint` to CI for `.github/workflows/*`.
- Optionally add `yamllint` for general YAML files.

2. Markdown:
- Add `markdownlint-cli2` to CI and optional pre-commit staged checks.

3. TOML:
- Add `taplo fmt --check` (or equivalent) in CI.

4. Shell:
- Add `shellcheck` for `.husky/*` and helper scripts.
- Optional `shfmt -d` for formatting checks.

5. Ripple:
- Keep IDE extension guidance.
- Add documented manual formatting rules (already partly documented) and investigate any available CLI validators.

6. Env sanity:
- Add a lightweight script to verify required env vars in `.env.local`/`.env.test` templates.

## Rollout Plan
1. Start in CI-only mode for new linters (non-blocking for one week).
2. Triage and fix baseline violations.
3. Flip to blocking checks in CI.
4. Add selective pre-commit staged checks for fast linters.

## Done When
- All major file types in the repo have at least one quality gate in CI.
- Hooks enforce fast checks for changed files where feasible.
- Documentation updated to reflect tooling and local setup commands.
