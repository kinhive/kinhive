## 2026-10-27 — fix: web root route with a query string

- Scope: packages/web/src/server.mts
- Why lightweight: One-line routing fix — the root route matched `req.url` exactly, so `/?refresh=...` missed the index.html branch and fell through to 404 "Not found". Strip the query/fragment before matching the page path (the static resolver already did). No new business logic.
- Risk check: web serves GET / and GET /?refresh=123 as index.html (200).
- Follow-up: none.
