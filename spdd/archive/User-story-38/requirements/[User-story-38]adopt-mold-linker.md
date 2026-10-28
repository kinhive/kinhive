# User Story 38: Adopt `mold` Linker for Faster Rust Link Times

## Summary

Replace the default `ld` linker with `mold` for x86_64 Linux targets to reduce Rust link times by 30-50%.

## Motivation

- Current link time: ~20-30s per binary
- `mold` is a modern parallel linker designed for speed
- No functional risk — only affects link phase, not compiled output correctness
- Applies to both local development and CI

## Acceptance Criteria

- [x] `mold` installed in devcontainer (Dockerfile apt install)
- [x] `.cargo/config.toml` configures mold as linker for `x86_64-unknown-linux-gnu`
- [x] CI workflow uses mold (install step in quality-and-unit + integration-and-e2e jobs)
- [x] Backend compiles and all tests pass with mold
- [x] Link time measured before/after (document in commit message)

## Implementation

1. Add `mold` to devcontainer packages (apt or download binary)
2. Create/update `.cargo/config.toml`:
   ```toml
   [target.x86_64-unknown-linux-gnu]
   linker = "clang"
   rustflags = ["-C", "link-arg=-fuse-ld=mold"]
   ```
3. Verify `cargo build` and `cargo test` succeed
4. Add mold install step to CI workflow (if not using shared image)

## Technical Notes

- Requires `clang` as the C compiler driver (to pass `-fuse-ld=mold`)
- `mold` binary must be in PATH
- No impact on macOS/Windows cross-compilation (config is target-scoped)
- Consider `lld` as fallback if mold causes issues on specific platforms

## Status

- State: Done
- Readiness: All acceptance criteria met — mold configured in .cargo/config.toml, devcontainer Dockerfile, and CI workflow

## Dependencies

- None

## Effort Estimate

Small (configuration change + devcontainer update)

## Archive

- archived: 2026-10-28
