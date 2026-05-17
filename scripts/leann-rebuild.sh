#!/usr/bin/env bash
# Rebuild the LEANN semantic index for kinhive (Story 58).
#
# Usage:
#   scripts/leann-rebuild.sh             # incremental rebuild
#   scripts/leann-rebuild.sh --force     # full rebuild from scratch
#   scripts/leann-rebuild.sh --recompute # rebuild without --no-recompute (slower init,
#                                        # smaller on-disk index, recomputes on query)
#
# Why this script (vs `leann build` directly):
#   - Pins the exact corpus scope: tracked source + SPDD prose, no generated
#     artifacts, no vendored deps, no `target/` / `node_modules/`.
#   - Pins the embedding model so different developers' indices stay
#     interchangeable.
#   - Survives spaces / brackets in story filenames.
#
# Spec: requirements/[User-story-58]leann-local-semantic-code-search.md

set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

# ── Corpus ──────────────────────────────────────────────────────────────────
# Tracked source files + SPDD prose. `git ls-files` keeps the index aligned
# with the repo's actual state (untracked drafts and generated artifacts stay out).
mapfile -t files < <(
  git ls-files \
    'packages/backend/src/**/*.rs' \
    'packages/backend/tests/**/*.rs' \
    'packages/web/src/**/*.mts' \
    'packages/web/src/**/*.ts' \
    'packages/web/src/**/*.tsrx' \
    'requirements/**/*.md' \
    'specs/**/*.md' \
    'spdd/**/*.md' \
    'docs/**/*.md' \
    '.github/copilot-instructions.md' \
    'AGENTS.md' \
    'README.md' \
  | grep -v '^packages/web/src/client/generated/'
)

if [ "${#files[@]}" -eq 0 ]; then
  echo "leann-rebuild: no tracked files matched corpus globs; aborting." >&2
  exit 1
fi

echo "leann-rebuild: indexing ${#files[@]} files into 'kinhive'..."

# ── Flags ───────────────────────────────────────────────────────────────────
extra_args=()
recompute_flag="--no-recompute"   # default: store embeddings on disk for fast queries
for arg in "$@"; do
  case "$arg" in
    --force|-f)
      extra_args+=("--force")
      ;;
    --recompute)
      recompute_flag="--recompute"
      ;;
    *)
      echo "leann-rebuild: unknown argument '$arg'" >&2
      exit 64
      ;;
  esac
done

# ── Build ───────────────────────────────────────────────────────────────────
exec leann build kinhive \
  --docs "${files[@]}" \
  --embedding-mode sentence-transformers \
  --embedding-model sentence-transformers/all-MiniLM-L6-v2 \
  --backend-name hnsw \
  "$recompute_flag" \
  "${extra_args[@]}"
