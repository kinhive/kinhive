# User Story 41: Tree-Sitter Based Advisory SPDD Lint

## Summary

Evolve the advisory SPDD lint script (`scripts/hooks/advisory-spdd-lint.sh`) to use tree-sitter AST diffing instead of regex heuristics for detecting behavior-changing code modifications.

## Motivation

The current advisory lint uses regex patterns (e.g., `\.route\(`, `StatusCode::FORBIDDEN`) to detect likely behavior changes. This has limitations:

- False positives: comments or string literals matching patterns
- False negatives: behavior changes that don't match any regex (new struct fields, changed enum variants, modified validation logic)
- Fragile: patterns must be manually maintained as code conventions evolve

Tree-sitter can parse Rust (and TypeScript) into concrete syntax trees, enabling structural diff analysis:

- Detect new/removed/modified function signatures
- Detect added/removed enum variants
- Detect changes to match arms in handlers
- Detect new impl blocks for traits
- Language-aware: ignores comments, string content, formatting

## Proposal

1. Use `tree-sitter-cli` or a lightweight Node.js script with `tree-sitter` + `tree-sitter-rust` packages
2. Parse the before/after versions of changed files
3. Compare AST nodes to identify structural changes vs. cosmetic changes
4. Output advisory warnings when structural changes are detected without `specs/` updates

### Architecture Options

**Option A: Node.js script** (recommended for this monorepo)

- Uses existing Node.js toolchain
- `tree-sitter` and `tree-sitter-rust` npm packages
- Script in `scripts/hooks/advisory-spdd-lint-ast.mjs`
- Called from the shell hook when Node is available

**Option B: Rust binary**

- Uses `tree-sitter` crate
- Compile as a small binary in `packages/backend/`
- Faster but adds build complexity

**Option C: Python script with tree-sitter bindings**

- Not recommended — adds Python dependency

## Status

- State: Done
- Readiness: All acceptance criteria met — `advisory-spdd-lint-ast.mjs` implemented with tree-sitter Rust/TS parsing, graceful fallback, integrated into pre-commit hooks

## Acceptance Criteria

- [x] Advisory lint detects structural Rust changes (new functions, changed signatures)
- [x] Advisory lint detects structural TypeScript changes (new exports, changed interfaces)
- [x] False positive rate < 10% on historical commits
- [x] Performance: < 2s for typical commit diff
- [x] Graceful fallback to regex when tree-sitter unavailable

## Dependencies

- tree-sitter npm packages or Rust crate
- Story 28 (advisory lint infrastructure) — completed

## Effort Estimate

Medium-Large (tree-sitter integration + AST diff logic + testing)

## Archive

- archived: 2026-10-28
