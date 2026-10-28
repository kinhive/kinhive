# User Story 58: LEANN Local Semantic Code Search via MCP

## Status

- State: Done
- Readiness: All four phases shipped. LEANN CLI + MCP server installed via `uv tool install` into the persistent `kinhive-uv-tools` volume; `kinhive` index built (1782 chunks / 189 docs / ~16 MB); `opencode.jsonc` registers the `leann` MCP server; rebuild script at `scripts/leann-rebuild.sh` wired into `pnpm leann:rebuild`.
- Priority: Medium (developer experience — gives Sisyphus and other coding agents low-latency, offline semantic search across the kinhive repo without burning model context on grep round-trips).
- Related:
  - https://github.com/yichuan-w/LEANN — graph-based selective recomputation vector index, "97% storage savings" pitch.
  - https://github.com/yichuan-w/LEANN/tree/main/packages/leann-mcp — MCP server distributed alongside the LEANN core CLI.
  - opencode MCP config: `opencode.jsonc` (or `~/.config/opencode/opencode.private.jsonc` for user-level install).

## Story

As a developer working on kinhive with AI coding agents,
I want a locally-installed LEANN MCP server backed by a semantic index of this repo,
so that agents can run semantic searches over our Rust + TypeScript + SPDD prose corpus without leaking source to a third-party retrieval service and without paying the latency cost of repeated grep round-trips through the model context.

## Problem

Today every "find the file that does X" exploration goes through `grep`/`ast-grep`/explore-agent fan-outs. That is fine for keyword and structural matches but loses on semantic queries like _"where do we decide that an inbound trust grant must NOT make us announce back to the granter?"_ or _"which file enforces the tracker tier-1 cap?"_. Those are meaning-shaped questions that the existing tools can't answer in one hop, so agents either spin or load too much into context.

A local vector index over the repo (with on-demand embedding recomputation as LEANN does it) gives:

1. Fast semantic answers without leaving the dev machine.
2. Zero data egress — important for SPDD-aligned guarantees and contributor trust.
3. A reusable retrieval surface for any MCP-aware agent (opencode, Claude Code, Cursor, Codex), without bespoke integration per client.

## Desired Outcome

- The LEANN CLI and MCP server are installed and discoverable on the dev machine.
- The kinhive repository is indexed under a stable name (`kinhive`).
- The index covers Rust source, TypeScript / TSRX source, SPDD prose (`requirements/`, `specs/`, `spdd/`), and top-level docs — but not vendored / generated artifacts (`target/`, `node_modules/`, `.tmp/`, build outputs, generated OpenAPI artifacts).
- The opencode MCP config registers the LEANN server so agents can call `leann_list` / `leann_search` from this project.
- The index can be rebuilt with one command after a substantial code change.

## Phases

### Phase 1: Install LEANN (host-level)

Install LEANN's CLI globally so the MCP entry point (`leann_mcp`) is on `PATH`:

```bash
uv tool install --torch-backend cpu leann-core --with leann
```

`--torch-backend cpu` is mandatory in this devcontainer: the default (`auto`)
pulls a multi-GB CUDA wheel that doesn't fit our memory budget and we have
no GPU to use it on. Same flag is hardcoded in `.devcontainer/post-create.sh`
so devcontainer rebuilds stay reproducible.

Acceptance:

1. `leann --version` prints a version.
2. `which leann_mcp` resolves to a path under `~/.local/share/uv/tools/...`.

### Phase 2: Build the kinhive index

Build a single repo-scoped index using only tracked files, so the corpus stays predictable and version-controlled:

```bash
# From the workspace root.
leann build kinhive \
  --docs $(git ls-files \
      'packages/backend/src/**/*.rs' \
      'packages/backend/tests/**/*.rs' \
      'packages/web/src/**/*.mts' \
      'packages/web/src/**/*.tsrx' \
      'packages/web/src/**/*.ts' \
      'requirements/**/*.md' \
      'specs/**/*.md' \
      'spdd/**/*.md' \
      'docs/**/*.md' \
      '.github/copilot-instructions.md' \
      'AGENTS.md' \
      'README.md') \
  --embedding-mode sentence-transformers \
  --embedding-model all-MiniLM-L6-v2 \
  --backend hnsw
```

Acceptance:

1. The `leann build` command exits 0.
2. `leann list` shows an entry named `kinhive`.
3. `leann search kinhive "directional trust announcement scoping"` returns at least one hit pointing into `packages/backend/src/protocol/content_announce.rs` or the related Story 18 spec/canvas.
4. Generated artifacts and vendored deps are explicitly **not** in the corpus (no hits under `packages/web/src/client/generated/`, `target/`, `node_modules/`).

### Phase 3: Wire the MCP server into opencode

Register the LEANN MCP server in `opencode.jsonc` so coding agents can call its tools from this project. Recommended placement is project-local (alongside `playwright` and `tsrx`) because the index is repo-specific:

```jsonc
{
	"mcp": {
		"leann": {
			"type": "local",
			"enabled": true,
			"command": ["leann_mcp"],
		},
	},
}
```

Acceptance:

1. Restarting the agent surfaces the `leann` MCP server in the tool list.
2. `leann_list` returns the `kinhive` index.
3. `leann_search` against `kinhive` returns the same hits as the CLI for the smoke-test query in Phase 2.

### Phase 4: Rebuild workflow

Document a one-line rebuild command in `docs/` or `AGENTS.md` so contributors can refresh the index after major work:

```bash
pnpm leann:rebuild   # wraps the Phase 2 build command, optionally with --no-recompute
```

Acceptance:

1. The command lives in either `package.json` scripts or a top-level shell helper that contributors can discover.
2. The script tolerates an existing index (LEANN handles the overwrite).

## Acceptance Criteria

- [x] `leann_mcp` is installed at `/home/node/.uv-tools/bin/leann_mcp` and survives container rebuilds (persistent `kinhive-uv-tools` volume + `uv` baked into the Dockerfile + `UV_TOOL_DIR` / `UV_TOOL_BIN_DIR` / `PATH` set in `devcontainer.json`).
- [x] An index named `kinhive` exists locally (`.leann/indexes/kinhive/`, ~16 MB) and indexes Rust, TS/TSRX, and SPDD prose — 1782 chunks across 189 documents.
- [x] The index excludes generated artifacts and vendored deps via the `git ls-files` corpus + `grep -v 'packages/web/src/client/generated/'` filter in `scripts/leann-rebuild.sh`.
- [x] `opencode.jsonc` registers the LEANN MCP server at project scope (`leann_mcp` over stdio).
- [x] A documented rebuild command exists: `pnpm leann:rebuild` (wraps `scripts/leann-rebuild.sh` with `--force` / `--recompute` flags).
- [x] Smoke-test passes: `leann search kinhive "directional trust announcement scoping"` returns top-5 hits all from the directional-trust analyses (top score 0.584; sources include `spdd/analysis/...bilateral-trust-and-sharing-primitives.md` and `spdd/analysis/GGQPA-008-...trust-announcement-ack-strategy.md`).

## Scope Out

- Re-indexing on every commit / file save — out of scope for this story; manual rebuild is fine.
- Hosting LEANN remotely — local-only by design.
- Replacing `grep`/`ast-grep`/`explore` agents — LEANN is a complement, not a replacement.
- Indexing other repos.

## Risk Assessment

| Risk                                                            | Severity | Mitigation                                                                                                                 |
| --------------------------------------------------------------- | -------- | -------------------------------------------------------------------------------------------------------------------------- |
| LEANN install pulls a heavy ML stack and bloats dev environment | Low      | Uses `uv tool install` so it lives in an isolated tool venv; single uninstall reverses it.                                 |
| Index drifts from real code after edits, returning stale paths  | Medium   | Document the one-command rebuild + recommend running it after large changes (Phase 4).                                     |
| MCP server start-up adds latency to agent sessions              | Low      | LEANN's MCP server is `stdio`, so it's only spawned by clients that opt in.                                                |
| Embedding model choice locks us in                              | Low      | `all-MiniLM-L6-v2` is small, well-known, and the build command can be re-run with a different `--embedding-model` cheaply. |

## SPDD Gate

This story is **lightweight SPDD**. Justification:

- It does not change runtime behaviour of kinhive.
- All edits land in tooling configs (`opencode.jsonc`) and a rebuild script — no spec or canvas needs to move.
- Use `spdd/review/lightweight-waiver.md` to record the change in the next commit, with `Behavior-Changed: no` in the trailer.

## Notes for Concurrent Agents

If LEANN is already installed and an index already exists when you pick this up, skip Phases 1-2 and verify acceptance criteria 1-3 directly. The index is local and per-developer; do not commit any LEANN data into the repo.

## Archive

- archived: 2026-10-28
