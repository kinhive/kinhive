## 2026-11-01 — feat(spdd): reserve user-story numbers atomically

- Scope: `scripts/spdd-next-story.sh` (new), `scripts/check-story-numbers.sh` (new), `package.json` (`check:story-numbers`), `docs/spdd-workflow-reference.md`, `AGENTS.md`.
- Why lightweight: tooling and docs only — no runtime code, no behavior change.
- Risk check: six parallel claims produced six distinct numbers against the live remote; claiming a taken number is rejected by the force-with-lease guard (verified "stale info"); the duplicate checker was proven against a fabricated duplicate (Story 101 on a throwaway branch) and passes clean on master plus open PRs.
- Follow-up: wire `check:story-numbers` into the periodic local CI substitute.
