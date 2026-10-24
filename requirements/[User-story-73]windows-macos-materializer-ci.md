# User Story 73: Windows and macOS materializers and CI coverage

## Status

State: Deferred
Readiness: Deferred until Windows and macOS become supported sync targets (not just producers). Requires a CI budget decision for `windows-latest`/`macos-latest` runner minutes, which are scarce alongside the already-exhausted Linux minutes.
Related: Story 71 (cross-OS path policy) slice B3

## Story

As an operator of a mixed-OS Kinhive network, I want the Windows and macOS-specific parts of the cross-OS path policy (Story 71 slice B3) verified in CI, so that materialization behavior on those platforms is proven rather than assumed.

## Problem

- Story 71 delivers the cross-OS path policy in slices. B1 (wire grammar, lossless producer, `cap-std` materialization) and B2 (name-mapping table, `LocalNamePolicy` for case-insensitive and SMB targets) cover the production platform (Linux) and the common NAS/Windows-target edge cases reachable from a Linux sharer.
- B3, the parts that only run on Windows or macOS **as the receiving side**, is explicitly deferred by Story 71:
  - Windows reserved-name and character escaping (`:`, `\`, `*?"<>|`, control characters, trailing dots/spaces, DOS device names like `CON`/`NUL`), 8.3 short-name and NTFS junction/reparse-point handling.
  - macOS NFD normalization and case-insensitive HFS+/APFS behavior in the materializer itself.
  - Windows/macOS CI jobs that would run `cargo test -p backend` for the materialization paths on native runners.
- Without these, Windows and macOS receivers are "best effort": behavior on those platforms is inferred from Linux tests plus the mapping-table design, not actually verified.

## Desired Outcome

- A GitHub Actions (or equivalent) CI matrix job that runs the backend materialization test suite on `windows-latest` and `macos-latest`, at least nightly if not per-PR, gated behind a label or manual trigger to control minute spend.
- Windows-specific tests: reserved-name materialization, trailing dot/space handling, 8.3 short-name collisions, junction and reparse-point containment, and case-insensitive collision aliasing actually exercised on NTFS.
- macOS-specific tests: NFC/NFD round-trip, case-insensitive HFS+/APFS collision aliasing, and Unicode normalization differences verified against a real macOS filesystem, not just the Rust normalization crate in isolation.
- Both platforms exercise `SafeRoot`/`cap-std` containment behavior for their own symlink/junction semantics (Windows junctions and reparse points, macOS symlinks).

## Migration Plan

1. Decide the CI budget: how many runs per day/week for Windows and macOS jobs, and whether they run on every push or only on a schedule.
2. Add `windows-latest` and `macos-latest` jobs to CI running the materialization and `SafeRoot`/`cap-std` test subset (not the full backend suite, which is heavy and Linux-centric elsewhere).
3. Port Story 71's Windows and macOS acceptance criteria (which are stated as "expected" in Story 71's design but not verified) into actual executable tests on these runners.
4. Fix any behavior the real runners reveal to differ from the Story 71 design assumptions.
5. Update Story 71's spec (TB-DOC-KEY v2, `LocalNamePolicy`) with any corrections.

## Verification

- CI matrix jobs are green on both `windows-latest` and `macos-latest` for the materialization test subset.
- At least one previously "assumed" behavior is verified or corrected by a real-run result (otherwise the tests are not actually testing anything new).

## Risks

- CI minutes: Windows and macOS runners cost significantly more than Linux. This is why the story is deferred, not because the work itself is enormous.
- Behavior drift between the design (written against documentation and prior art) and real NTFS/APFS/HFS+ behavior.

## Out of Scope

- Making Kinhive a first-class Windows/macOS desktop app (UI, packaging).
- Windows-specific auth or service integration.

## Acceptance Criteria

1. **Given** a CI run on `windows-latest`
   **When** the materialization test subset runs
   **Then** reserved names (`CON`, `NUL`, `COM1`), trailing dots/spaces, and case-collision aliasing are each verified against real NTFS behavior.

2. **Given** a CI run on `macos-latest`
   **When** the materialization test subset runs
   **Then** NFC/NFD normalization and case-insensitive HFS+/APFS collision aliasing are each verified against real filesystem behavior.

3. **Given** either platform
   **When** a test exercises `SafeRoot` containment with a platform-native reparse point/junction/symlink pointing outside the mirror root
   **Then** nothing is written outside the root, verified with real filesystem observation, not just unit-test assertion of the return value.
