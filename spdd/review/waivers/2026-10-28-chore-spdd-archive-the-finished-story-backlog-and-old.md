## 2026-10-28 — chore(spdd): archive the finished-story backlog and old waiver entries

- Scope: `scripts/spdd-archive.sh` (waiver-log parsing and link-rewrite fixes), 30 `requirements/[User-story-*]` cards moved to `spdd/archive/User-story-*/`, 55 old waiver entries moved to `spdd/archive/lightweight-waiver-2026-05.md`, entry template moved to `spdd/template/lightweight-waiver-entry.md`, `requirements/README.md` regenerated.
- Why lightweight: mechanical run of the existing archival tooling plus small shell fixes — no source, test, or behavior change.
- Risk check: `spdd-archive.sh check` reports nothing archivable afterwards; every relative markdown link in the tree resolves (only pre-existing broken links in `spdd/analysis/0*-*.md` remain); the dashboard renders 53 active / 30 archived; a second `waivers` run is a no-op.
- Follow-up: three non-markdown `Spec:` references still name pre-archive paths (`packages/backend/tests/multi_peer_download.rs`, `packages/backend/tests/common/test_download_cluster.rs`, `scripts/leann-rebuild.sh`); the two `[User-story-68]` cards remained an ID collision (resolved later 2026-10-28: living-docs card renumbered to Story 92).
