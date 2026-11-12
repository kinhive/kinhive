## 2026-11-12 — fix(web): bound proxied /api request bodies, preserve raw bytes, and sanitize 502 errors

- Scope: `packages/web/src/server.mts`, `packages/web/src/server.test.mts`, `specs/web-infrastructure.md`
- Why lightweight: targeted root-cause security, framing, and memory-bound bugfix in `packages/web/src/server.mts` (unbounded `body += chunk` UTF-8 string concatenation + hop-by-hop `Content-Length` desync hang on non-UTF-8 bytes + internal error leakage in `502` responses)
- Risk check: confined to the Node HTTP `/api` proxy handler; 2 MiB body cap matches axum's `Json` extractor ceiling; identity/auth headers continue to forward verbatim per `DELEGAUTH-001`
- Follow-up: none — `specs/web-infrastructure.md` (`WEBPROXY-003`, `WEBPROXY-004`) and integration tests updated in the same commit
