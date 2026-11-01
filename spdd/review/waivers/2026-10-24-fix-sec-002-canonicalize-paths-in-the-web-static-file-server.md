## 2026-10-24 — fix(sec-002): canonicalize paths in the web static file server

- Scope: packages/web/src/server.mts, packages/web/src/server.test.mts
- Why lightweight: Security fix for audit finding SEC-002 (path traversal, proof reproduced). The static handler now strips query/fragment, percent-decodes (rejecting malformed/NUL), resolves and prefix-checks against the web root, then realpath-checks both sides so symlinks cannot escape. 13 regression tests (raw ../, encoded, double-encoded, backslash, malformed/NUL, symlink escape) verified RED before and GREEN after.
- Risk check: Web suite 135/135, lint and typecheck clean; the audit probe returns 404 for every traversal payload and 200 for legitimate files.
- Follow-up: none.
