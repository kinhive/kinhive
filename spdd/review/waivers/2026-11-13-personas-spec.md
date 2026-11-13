## 2026-11-13 — docs(specs): add the personas spec and name a participant a device

- Scope: `specs/personas.md` (new), `packages/web/src/client/i18n/pl.mts`, `packages/web/src/client/i18n/en.mts`, `.github/instructions/web.instructions.md`, `README.md`.
- Why lightweight: the new spec records audience and naming rules only — no `*-NNN` IDs, no bound tests, no behaviour change. The i18n edit renames one label (`peers.person`: Osoba → Urządzenie, Person → Device) because the backend identity is a node, not a person; the existing unit test reads the label through `t()`, so it stays green without edits.
- Verification: `bash scripts/check-spec-ids.sh` → 140 normative statements, all with IDs, 0 findings; `SharePeerList.test.mts` 3/3 pass; `pnpm check:spec-links` and Prettier run in CI.
- Follow-up: the remaining persona work (tiering of individual features, the attention-queue thresholds as behaviour) belongs to the home-page card, not here.
