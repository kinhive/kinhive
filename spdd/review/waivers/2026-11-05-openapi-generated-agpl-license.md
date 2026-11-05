## 2026-11-05 — chore(openapi): regenerate the spec for the AGPL license metadata

- Scope: `packages/web/src/client/generated/openapi.json` (`info.license`).
- Why lightweight: regenerated artifact only. `31adb20 chore(license): adopt AGPL-3.0-only`
  set `license = "AGPL-3.0-only"` on the backend crate, and `utoipa` copies the crate
  license into `info.license`, so the committed document still claimed an empty license
  name while the binary emits the SPDX identifier. No source, route, schema or behaviour
  change: the diff is `"name": ""` → `"name": "AGPL-3.0-only"` plus `"identifier"`.
- Risk check: regenerated with `pnpm generate:openapi` against `origin/main` (`63f46a8`),
  not hand-edited. Only `openapi.json` moves — `openapi.d.ts` and `openapi.zod.mts` derive
  from paths/components, not `info`, and came out byte-identical. `pnpm check:openapi:generated`
  is green on the result. The web client does not read `info.license`; typecheck unaffected.
- Follow-up: none. `check:openapi:generated` only runs in the release-e2e leg of the full
  `CI` workflow, which is why the stale artifact reached `main` through #303.
