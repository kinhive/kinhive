## 2026-12-13 — revert(space-control-plane): drop the parallel node start in joined_pair

- Scope: `packages/backend/tests/space_control_plane.rs`
- Why lightweight: review follow-up reverting a one-line test-fixture idiom (`tokio::try_join!` back to two sequential `TestNode::start().await`); no production code, spec or API touched.
- Risk check: the two nodes bind independent loopback endpoints and tempdirs, so either form is correct. Parallel startup showed no measurable gain: warm runs of `grant_epoch_is_carried_by_the_snapshot` stay at 0.27–0.30 s with both forms (8 runs per variant, same box). `cargo nextest run --test space_control_plane`: 25/25 pass.
- Follow-up: none.
