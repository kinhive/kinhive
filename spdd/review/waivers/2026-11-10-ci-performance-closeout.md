## 2026-11-10 — chore(ci): pin rust-analyzer to check and close out Story 40 levers

- Scope: `.vscode/settings.json` (set `rust-analyzer.check.command` to `"check"`) and `docs/09-ci-performance-analysis.md` (record items 5, 6 and 8 as not adopted with current `ci.yml` / `devcontainer.json` line references, and mark item 10 as shipped).
- Why lightweight: editor configuration one-liner and reference documentation refresh closing out the remaining items of Story 40 (#161). No runtime, protocol, schema or CI workflow behavior changes.
- Risk check: `prettier --check` passes on `.vscode/settings.json`, `docs/09-ci-performance-analysis.md` and this waiver file; `check-image-pins` and `check-spec-links` exit 0. Workspace discovery remains rooted at `/Cargo.toml` so future workspace crates are picked up without `linkedProjects` drift.
- Follow-up: when #374 adds `kinhive-protocol` to root `Cargo.toml`, include its `Cargo.toml` and dummy `src/lib.rs` in `packages/backend/Dockerfile` as noted in section 8.
