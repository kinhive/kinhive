## 2026-10-28 — docs(ui): spec the boot shell and drawer navigation

- Scope: specs/ui-components.md (new "App Shell and Drawer Navigation" chapter: UISHELL-001…005 for the boot sequence and the shared header/navigation source, NAVDRAW-001…007 for the drawer contract, every statement bound to a named test), packages/web/e2e/ui-smoke.spec.mts and packages/web/src/client/components/**tests**/AppNav.test.mts (comment-only `Spec:` citations naming the bound tests).
- Why lightweight: living-docs chapter for the shell behavior PR #82 introduces (Story 94 follow-up) plus the Story 68 statement-ID binding; the test-file diff is comment-only `Spec:` lines with no assertion or behavior change.
- Risk check: `bash scripts/check-spec-links.sh` green (49 normative statements, 49 IDs, all cited by tests, no duplicate or dangling IDs); AppNav unit 8/8 green; prettier clean on the touched files; no source files touched.
- Follow-up: none — the boot-shell/drawer spec gap flagged in PR #82's notes is closed by this chapter.
