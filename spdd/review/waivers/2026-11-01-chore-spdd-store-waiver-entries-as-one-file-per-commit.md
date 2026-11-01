## 2026-11-01 — chore(spdd): store waiver entries as one file per commit

- Scope: `spdd/review/lightweight-waiver.md` split into `spdd/review/waivers/*.md` (one file per entry), `scripts/hooks/precommit-spdd-gate.sh` (waiver glob), `scripts/spdd-archive.sh` (reads and archives the entry directory), `spdd/template/lightweight-waiver-entry.md`, `docs/spdd-workflow-reference.md`, `AGENTS.md`, `.github/copilot-instructions.md`, `.gitattributes`.
- Why lightweight: tooling and docs only — no runtime code, no behavior change.
- Risk check: gate glob and archiver exercised locally (`check`, `waivers --days 0` twice for idempotence); entry bodies carried over byte-identical from the old log.
- Follow-up: the story-number allocator lands in the next commit.
