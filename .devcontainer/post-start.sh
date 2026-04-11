#!/usr/bin/env bash
set -euo pipefail

# Volumes are often created as root on rebuild; transfer ownership to vscode user (1000:1000 is standard in dev containers).
# Use explicit UIDs to avoid issues with id resolution in startup context.
sudo mkdir -p .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git
sudo chown -R 1000:1000 .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git

# Verify Docker is available (provided by docker-outside-of-docker feature)
if command -v docker &> /dev/null; then
	echo "✓ Docker is ready: $(docker --version)"
	echo "✓ Docker Compose is available: $(docker compose version 2>/dev/null || echo 'via: docker compose')"
fi
