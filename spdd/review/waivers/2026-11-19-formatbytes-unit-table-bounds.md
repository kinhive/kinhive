## 2026-11-19 — fix(web): clamp formatBytes unit index and cover PiB

- Scope: `packages/web/src/client/utils/formatters.mts`, `packages/web/src/client/utils/formatters.test.mts`, `specs/web-infrastructure.md`, `spdd/review/waivers/2026-11-19-formatbytes-unit-table-bounds.md`.
- Why lightweight: root-cause bugfix in a pure display helper. `Math.floor(Math.log(bytes)/Math.log(1024))` produced an out-of-range index for inputs >= 1 PiB, fractional byte counts and non-positive/NaN input, rendering "1.00 undefined"/"NaN undefined" in `SelectionTreePanel` sizes; `Infinity` additionally clamped to `PiB` and rendered "Infinity PiB". The fix guards non-finite and non-positive input, adds `PiB` to the unit table and clamps the index. No API, schema or behavior contract changes.
- Risk check: behavior change is confined to previously-broken renders; verified via `pnpm lint`, `pnpm format:check`, `cargo fmt --all --check`, `cargo clippy --workspace --tests -- -D warnings`, and `pnpm test:frontend:unit` (7 formatter tests pass, including new regression cases).
- Follow-up: none.
