#!/usr/bin/env bash
# Shared helper: called by both post-create.sh and post-start.sh.
# Volumes can be created as root by Docker; ensure the node user (1000:1000)
# owns every writable directory before any tooling tries to write into them.
# Safe to run multiple times (mkdir -p and chown are idempotent).
set -euo pipefail

DIRS=(
	.pnpm-store
	node_modules
	.turbo
	/commandhistory
	/usr/local/cargo/registry
	/usr/local/cargo/git
	/home/node/.local
	/home/node/.local/share/opencode
	/home/node/.local/share/pnpm
	/home/node/.local/state/opencode
	/home/node/.cache/opencode
	/home/node/.cache/copilot
	/home/node/.cache/ms-playwright
	/home/node/.cache/huggingface
	/home/node/.uv-tools
	/home/node/.leann
)

sudo mkdir -p "${DIRS[@]}"
sudo chown -R 1000:1000 "${DIRS[@]}"
