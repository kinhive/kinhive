## 2026-11-13 — test(backend): bind the diagnostics bundle cap at its boundary

- Scope: `packages/backend/src/handlers/diagnostics.rs` (the size check is extracted into
  `enforce_bundle_cap(archive, cap)` and covered by two unit tests), `specs/api-surface.md`
  (DIAG-001 gains the measured worst case and names the new bound tests).
- Why lightweight: the guard already shipped with #437 and its behaviour is unchanged — the same
  comparison, the same `413`, the same message. The change moves the check behind a seam so a test
  can exercise it, and corrects a spec clause that claimed a bound test it did not have. No new
  endpoint, dependency, protocol or configuration.
- Risk check: `cargo nextest run --lib -E 'test(bundle_)'` green; the new test asserts `cap - 1` and
  `cap` pass, `cap + 1` answers `413`, and the body names both the observed size and the cap. The
  endpoint path is unchanged apart from calling the extracted function, and the existing
  `api_diagnostics` suite still covers the response shape.
- Follow-up: none — the 8 MiB constant and the ring caps stay as they are.
