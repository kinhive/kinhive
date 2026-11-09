## 2026-11-09 — fix(specs): renumber the re-share block to AUTH-032..AUTH-040

- Scope: `specs/authorization.md` (§ Transitive Re-Share Write Forward, AUTH-016 cross-reference), `specs/conformance-audit.md` (CONFORM-001/002 findings), `packages/backend/tests/reshare_write_forward.rs` (Spec: citations only).
- Why lightweight: the ID collision is a bookkeeping defect, not a behaviour change. PR #313 landed AUTH-022..AUTH-030 next to the AUTH-022 that the revocation-transport change already owns; the later block is renumbered to the next free range and its citations follow. No statement text, test body or code path changes.
- Risk check: `bash scripts/check-spec-links.sh` passes with "ID integrity clean" (was: ID integrity gate 1 finding, duplicate AUTH-022, CI run 42548143168); every renumbered ID keeps its bound test, and the revocation AUTH-022 keeps all its existing citations (`auth_hook.rs`, `revocation_transport.rs`, `src/auth.rs`, `docs/10-deployment.md`).
- Follow-up: archived planning artifacts under `spdd/analysis/` and `spdd/prompt/` still name the old range; they are dated records, not the living surface.
