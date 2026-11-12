## 2026-11-12 — docs(specs): advance conformance audit cursor past history rewrite (#330)

- Scope: `specs/conformance-audit.md`
- Why lightweight: spec/audit cursor update completing Story #330 AC1–AC5 — repairs the pre-rewrite cursor (`c3c95fa8d373`, rewritten to `07ef02f5061b` by #190 `git filter-repo`) and advances `Audited through:` to `eba657b838e2aea6ec10b8015de845ad14262158 (2026-11-12)` after running the full conformance checklist (`07ef02f5061b..eba657b838e2`) without re-reporting unchanged `CONFORM-003`
- Risk check: single-line cursor update in `specs/conformance-audit.md`; `check-spec-links.sh` and step-0 script verified
- Follow-up: none
