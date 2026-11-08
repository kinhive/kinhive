## 2026-11-08 — docs(specs): make the conformance audit incremental with a cursor

- Scope: `specs/conformance-audit.md` (audited-through cursor, checklist step 0, first-run note), `spdd/review/waivers/2026-11-08-conformance-audit-cursor.md`.
- Why lightweight: docs-only spec edit. It adds an audit procedure and its cursor; no code, API, schema or runtime behaviour changes, and the existing `CONFORM-NNN` entries are untouched.
- Risk check: the copy-pasteable command was extracted from the document and run verbatim twice — without a cursor (90-day fallback, grouped output recorded in the PR) and with the cursor set (delta reduced to the audit's own file). `scripts/check-spec-links.sh` exits 0 and `prettier --check` passes.
- Follow-up: none.
