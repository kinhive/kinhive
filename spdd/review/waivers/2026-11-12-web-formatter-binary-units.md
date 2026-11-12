## 2026-11-12 — fix(web): spell the byte formatter's binary units as KiB/MiB/GiB

- Scope: `packages/web/src/client/utils/formatters.mts` (the `sizes` table), `packages/web/src/client/utils/formatters.test.mts` (test names and expected strings), `specs/web-infrastructure.md` § "Byte Formatter", `docs/07-testing-strategy.md` (three RSS budget lines), `docs/10-deployment.md` (one stack-footprint line).
- Why lightweight: the tail of the owner's #393 review ask ("let's make all Units correct in the project"). `formatBytes` divides by 1024, so the labels it printed were binary units under decimal names. No value, threshold or control flow changes.
- Risk check: the only consumer of `formatBytes` is its own test file — `shortId` is what the components import — so no rendered surface changes. `vitest run src/client/utils/formatters.test.mts` is 4/4 green, `prettier --check` is clean on all five files, and `scripts/check-spec-links.sh` passes (the edited spec heading is unchanged, only its bullet text).
- Follow-up: none. `docs/10-deployment.md` keeps "1 GB RAM" for the VPS spec, where the provider's advertised decimal unit is the honest one.
