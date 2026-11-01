## 2026-10-22 — Prettier 3.9.10 reformat (union types + markdown tables)

- Scope: packages/web/src/client/** (18 .tsrx/.mts files), docs/spdd-migration.md, docs/spdd-workflow-reference.md
- Why lightweight: formatting-only change from the prettier 3.8.3 → 3.9.10 bump in the tier-1 dependency update. No behavior or logic change.
- Risk check: `pnpm format:check` clean after change; diff is purely line-wrap (union-type collapses, markdown table column reflow). No semantic changes.
- Follow-up: None.
