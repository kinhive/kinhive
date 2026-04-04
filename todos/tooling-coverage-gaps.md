# Close Tooling Coverage Gaps Across File Types

## Context
- Tooling is strong for TypeScript/JavaScript and Rust, but several file types lack consistent checks in hooks and CI.
- Goal: ensure each major file type has at least one reliable quality gate.

## Phase 1: Establish CI Checks (Non-Blocking)
- [ ] Add `actionlint` for `.github/workflows/*` validation.
- [ ] Add markdown linting (for example `markdownlint-cli2`).
- [ ] Add TOML format/lint check (for example `taplo fmt --check`).
- [ ] Add shell script linting (`shellcheck`) for hook/scripts paths.
- [ ] Add optional shell formatting check (`shfmt -d`) if team accepts style impact.

## Phase 2: Address Baseline and Project-Specific Gaps
- [ ] Fix baseline violations surfaced by CI checks.
- [ ] Define Ripple file policy: documented manual formatting conventions plus any available CLI validation.
- [ ] Add lightweight env-shape validation for required keys in template env files.

## Phase 3: Enforce and Integrate
- [ ] Flip new CI checks from non-blocking to blocking after baseline stabilization.
- [ ] Add selective fast staged checks in hooks for changed files.
- [ ] Update docs with local install/run commands for all enabled tooling.

## Current Gap Inventory
- Ripple files (`*.ripple`): limited automated lint coverage.
- YAML (`*.yml`, `*.yaml`): missing general lint policy.
- Markdown (`*.md`): missing CI lint pass.
- TOML (`Cargo.toml`, others): missing standardized check.
- Shell scripts (`.husky/*`, scripts): missing lint/format checks.
- Env templates (`.env.*`): missing required-key shape validation.

## Acceptance Criteria
- [ ] All major file types have at least one CI quality gate.
- [ ] Hooks enforce fast checks on changed files where practical.
- [ ] Contributor docs reflect tooling requirements and local commands.
