#!/usr/bin/env bash
set -euo pipefail

# Volumes are often created as root on rebuild; transfer ownership to vscode user (1000:1000 is standard in dev containers).
# Use explicit UIDs to avoid issues with id resolution in startup context.
sudo mkdir -p .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git
sudo chown -R 1000:1000 .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git

copilot plugin marketplace add obra/superpowers-marketplace
if ! copilot plugin list | grep -q 'superpowers@superpowers-marketplace'; then
	copilot plugin install superpowers@superpowers-marketplace
fi
