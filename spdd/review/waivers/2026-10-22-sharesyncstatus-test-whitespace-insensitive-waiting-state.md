## 2026-10-22 — ShareSyncStatus test: whitespace-insensitive waiting-state assertion

- Scope: packages/web/src/client/components/**tests**/ShareSyncStatus.test.mts
- Why lightweight: Bugfix with clear root cause. The prettier 3.9.10 reformat (PR #13) wrapped the "Sync status will appear here after this folder starts exchanging changes." string literal in `ShareSyncStatus.tsrx` across two lines, inserting a newline into the rendered `textContent`. The test asserted the exact substring "starts exchanging changes", which no longer matched the whitespace-joined text. Test-only — normalize whitespace before asserting.
- Risk check: Test-only change; the component's browser output is unaffected (HTML collapses the whitespace). Full frontend unit suite 123/123 passes locally.
- Follow-up: None.
