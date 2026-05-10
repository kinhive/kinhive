# User Story 21: Extend Memory Budget Testing Cases

## Status

- State: Draft
- Readiness: Proposed — no detailed acceptance criteria yet
- Priority: Medium (regression guard hardening)
- Depends on: Story 1 (memory budget infrastructure — Done)

## Story

As a backend maintainer,
I want to extend the memory budget regression test suite beyond the current baseline cases,
so that more allocation-sensitive paths are guarded against accidental growth.

## Background

Story 1 established the memory budget testing infrastructure with `#[ignore]` tests that run in CI under the `memory-budget` job. The current coverage is a baseline. This story expands the suite to cover additional allocation-sensitive scenarios.

## Potential Areas (to be detailed)

- Large manifest reconciliation (10K+ entries)
- Concurrent sync sessions memory ceiling
- Projection cache rebuild memory usage
- Event replay memory for large streams
- Blob download buffer sizing
- Trust state cache with many peer pairs

## Acceptance Criteria

_To be defined when this story is prioritized._

## Scope Out

- Runtime memory profiling tooling (separate concern)
- Heap allocation tracking in production (observability story)
