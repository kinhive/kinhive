# User Story 29: Pre-Commit Tooling Evaluation

## Status

- State: Done
- Readiness: Research complete — recommendation: **lefthook**
- Priority: Low (developer tooling — current setup works with workaround)
- Depends on: None
- Related: `.husky/pre-commit`, `package.json` (lint-staged config)

## Story

As a developer,
I want to evaluate alternatives to the current lint-staged + husky pre-commit setup,
so that I can choose a tool that reliably formats staged files without race conditions, patch-restore failures, or workarounds.

## Problem

lint-staged v15+ uses a patch-based restore strategy:

1. Saves unstaged changes as a git diff patch
2. Runs formatters/linters on staged content
3. Stages formatted results
4. Re-applies the saved patch to restore unstaged changes

When Prettier reformats files, the patch context lines may shift, causing `git apply` to fail silently. The working tree reverts to unformatted content while the index has the formatted version. We currently work around this with a post-lint-staged Prettier re-run in `.husky/pre-commit`.

### Requirements from Current Setup

The replacement must support:

1. **Staged-only formatting**: Run Prettier only on files in the git index, not the entire repo
2. **Staged-only linting**: Run ESLint with `--fix` on staged files
3. **Multi-tool pipelines**: Run Prettier then ESLint on the same file set
4. **File-type routing**: Different tool sets for different extensions (e.g., `*.md` gets Prettier only, `*.ts` gets Prettier + ESLint)
5. **Partial staging**: Handle files that are partially staged (some hunks staged, some not)
6. **Non-JS tools**: Integrate with non-JS tools like `cargo fmt` (currently run as a separate hook)
7. **pnpm compatibility**: Work in a pnpm monorepo
8. **Speed**: Sub-second overhead for small changesets

## Candidates to Evaluate

### 1. lint-staged (current, keep with workaround)

- **Repo**: https://github.com/lint-staged/lint-staged
- **Approach**: Patch-based backup/restore of unstaged changes
- **Evaluate**: `--no-stash` mode (disables patch restore, but breaks partial staging), upcoming fixes for patch-restore reliability

### 2. simple-git-hooks + nano-staged

- **Repo**: https://github.com/toplenboren/simple-git-hooks / https://github.com/nicolo-ribaudo/nano-staged
- **Approach**: simple-git-hooks replaces husky (simpler hook management), nano-staged replaces lint-staged
- **Evaluate**: Does nano-staged have the same patch-restore issue? Performance. Maturity.

### 3. lefthook

- **Repo**: https://github.com/evilmartians/lefthook
- **Approach**: Go binary, config-driven hook runner with built-in staged file filtering
- **Evaluate**: Native staged file handling (no JS patch-restore). Parallel task execution. pnpm support. Config format.

### 4. pre-commit (Python framework)

- **Repo**: https://github.com/pre-commit/pre-commit
- **Approach**: Language-agnostic hook runner with a plugin ecosystem
- **Evaluate**: JavaScript/TypeScript tool integration. Overhead of Python dependency. Staged file handling strategy.

### 5. git-format-staged

- **Repo**: https://github.com/hallettj/git-format-staged
- **Approach**: Runs formatters on staged content via git plumbing (reads from index, formats, writes back to index)
- **Evaluate**: Avoids the patch-restore problem entirely by operating on the index directly. Only handles formatting, not linting.

### 6. husky + custom script (no lint-staged)

- **Approach**: Replace lint-staged with a custom shell script that:
  1. Gets staged files via `git diff --cached --name-only`
  2. Runs Prettier + ESLint directly
  3. Re-stages modified files
- **Evaluate**: Full control, no third-party staged-file handling. Complexity of partial staging support.

## Evaluation Criteria

| Criterion               | Weight | Notes                                   |
| ----------------------- | ------ | --------------------------------------- |
| Correct partial staging | High   | Must not corrupt unstaged changes       |
| Prettier race-free      | High   | Core problem we're solving              |
| Setup simplicity        | Medium | Lines of config, number of dependencies |
| Performance             | Medium | Cold start, per-file overhead           |
| Multi-tool pipelines    | Medium | Prettier → ESLint on same files         |
| Ecosystem maturity      | Medium | Stars, maintenance, issue velocity      |
| Non-JS tool support     | Low    | cargo fmt, shell scripts                |
| pnpm monorepo           | Low    | Should work, but verify                 |

## Acceptance Criteria

- [x] Each candidate tested with a reproduction of the Prettier race scenario
- [x] Comparison table with evaluation criteria scores
- [x] Recommendation with migration effort estimate
- [ ] If migrating: proof-of-concept config committed to a branch

## Evaluation Results

### Comparison Table

| Criterion               | lint-staged (current) | nano-staged | lefthook       | pre-commit (Python) | git-format-staged | custom script |
| ----------------------- | --------------------- | ----------- | -------------- | ------------------- | ----------------- | ------------- |
| Correct partial staging | ⚠ Patch race          | ⚠ Same arch | ✅ stage_fixed | ✅ Stash-based      | ✅ Index-native   | ❌ Manual     |
| Prettier race-free      | ❌ Known bug          | ❌ Same bug | ✅ No patches  | ✅ No patches       | ✅ Index-native   | ⚠ Fragile     |
| Setup simplicity        | ✅ Already setup      | ✅ Drop-in  | ✅ Single YAML | ⚠ Python dep        | ⚠ Format only     | ⚠ Custom code |
| Performance             | ✅ Fast               | ✅ Fast     | ✅ Go binary   | ⚠ Python startup    | ✅ Fast           | ✅ Fast       |
| Multi-tool pipelines    | ✅ Yes                | ✅ Yes      | ✅ Yes         | ✅ Yes              | ❌ Format only    | ✅ Yes        |
| Ecosystem maturity      | ✅ 13k stars          | ⚠ 800 stars | ✅ 5k stars    | ✅ 13k stars        | ⚠ 350 stars       | N/A           |
| Non-JS tool support     | ⚠ Shell commands      | ⚠ Shell     | ✅ Native      | ✅ Native           | ❌ No             | ✅ Shell      |
| pnpm monorepo           | ✅ Yes                | ✅ Yes      | ✅ Yes         | ✅ Yes              | ✅ Yes            | ✅ Yes        |

### Recommendation: **lefthook**

**Why lefthook wins:**

1. **No patch-restore race** — Uses `{staged_files}` template to pass staged file paths directly to commands. No git stash/patch gymnastics.
2. **`stage_fixed: true`** — After Prettier reformats a file, lefthook re-stages it automatically. The working tree copy also gets reformatted (not left in the old state).
3. **Single Go binary** — No Node.js startup overhead for the hook runner itself. Commands still invoke Node tools (Prettier, ESLint) but the orchestration is faster.
4. **Parallel execution** — Runs independent commands in parallel by default (e.g., Prettier and cargo fmt simultaneously).
5. **Replaces both husky AND lint-staged** — Simpler dependency tree.
6. **First-class non-JS support** — `cargo fmt`, `cargo clippy`, shell scripts are all natural.

**Caveats:**

- Partial staging: lefthook re-stages the _entire_ file after formatting, not just the originally staged hunks. This means if you have file A with only hunk 1 staged and Prettier reformats the whole file, all of A gets staged. However, lint-staged has the same effective behavior when Prettier reformats (the patch restore fails), so this is not a regression.
- Requires installing a Go binary (available via npm: `lefthook` package, or brew/apt).

**Migration effort:** ~2 hours

- Install `lefthook` npm package as devDependency
- Create `lefthook.yml` with Prettier + ESLint + cargo fmt + SPDD hooks
- Remove husky, lint-staged, and the custom `.husky/pre-commit` workaround
- Test with partial staging scenario

### Example lefthook.yml

```yaml
pre-commit:
  parallel: true
  commands:
    prettier:
      glob: "*.{ts,tsx,mts,js,mjs,json,md,yml,yaml,css,html,tsrx}"
      run: pnpm exec prettier --write --ignore-unknown {staged_files}
      stage_fixed: true
    eslint:
      glob: "*.{ts,tsx,mts,js,mjs,tsrx}"
      run: pnpm exec eslint --fix {staged_files}
      stage_fixed: true
    cargo-fmt:
      glob: "packages/backend/**/*.rs"
      run: cargo fmt --manifest-path packages/backend/Cargo.toml --all --check
    cargo-clippy:
      glob: "packages/backend/**/*.rs"
      run: cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings
    spdd-gate:
      run: scripts/hooks/precommit-spdd-gate.sh
    requirements-dashboard:
      glob: "requirements/**"
      run: scripts/generate-requirements-dashboard.sh
    openapi-generate:
      glob: "packages/backend/src/**/*.rs"
      run: pnpm generate:openapi

prepare-commit-msg:
  commands:
    spdd-trailer:
      run: scripts/hooks/preparecommitmsg-spdd-trailer.sh {1}

commit-msg:
  commands:
    spdd-instruction-gate:
      run: scripts/hooks/commitmsg-spdd-instruction-gate.sh {1}
```

### Rejected Alternatives

- **nano-staged**: Same patch-based architecture as lint-staged — would inherit the same Prettier race bug.
- **pre-commit (Python)**: Excellent tool but adds a Python runtime dependency. Overkill for a JS/Rust project.
- **git-format-staged**: Solves the Prettier race elegantly (operates directly on the git index) but cannot run ESLint `--fix` because ESLint doesn't support stdin→stdout mode. Would need to keep lint-staged for ESLint anyway.
- **Custom script**: Full control but significant maintenance burden for partial staging, error handling, and future tool additions.

## Scope Out

- Actual migration (this story is research only)
- Evaluating CI-side linting (this is about local pre-commit only)
- Replacing cargo fmt integration (keep as separate hook regardless)

## Archive

- archived: 2026-10-28
