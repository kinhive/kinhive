## 2026-11-08 — fix(specs): stop counting <…> placeholders as path claims

- Scope: `scripts/check-spec-paths.sh` (classify angle-bracket tokens as
  advisory placeholders, report the count, cover it in `--self-test`),
  `specs/conformance-audit.md` (step 5 wording), `docs/spdd-workflow-reference.md`
  (§ Living Spec Conventions, Path rot).
- Why lightweight: tooling bugfix restoring a gate that two individually green
  PRs broke on merge. No product behaviour, API, schema, event or wire change.
- Risk check: the only classification change is that a token containing `<` or
  `>` is skipped as advisory instead of treated as a path claim; the self-test
  still proves an absent real path fails with spec:line and path, that an
  allowlisted absence passes, and that a reasonless entry fails. Measured on the
  merged tree: `bash scripts/check-spec-links.sh` exits 1 on `origin/main`
  (`specs/conformance-audit.md:35: specs/<name>.md does not exist`) and exits 0
  on this branch.
- Follow-up: none.
