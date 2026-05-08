#!/usr/bin/env bash
set -euo pipefail

# Volumes are often created as root on rebuild; transfer ownership to the node user (1000:1000 is standard in dev containers).
# Use explicit UIDs to avoid issues with id resolution in startup context.
sudo mkdir -p .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git /home/node/.config/opencode /home/node/.local/share/opencode /home/node/.local/state/opencode /home/node/.cache/opencode
sudo chown -R 1000:1000 .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git /home/node/.config/opencode /home/node/.local/share/opencode /home/node/.local/state/opencode /home/node/.cache/opencode

# Verify Docker is available (provided by docker-outside-of-docker feature)
if command -v docker &> /dev/null; then
	echo "✓ Docker is ready: $(docker --version)"
	echo "✓ Docker Compose is available: $(docker compose version 2>/dev/null || echo 'via: docker compose')"

	# If the compose network exists, auto-connect this devcontainer to it so
	# that Playwright tests can reach compose services by DNS name.
	# The network name is derived from the compose project name + network key.
	# We search for any network ending with "_kinhive-network" to be directory-agnostic.
	COMPOSE_NETWORK="$(docker network ls --format '{{.Name}}' | awk '/_kinhive-network$/ { print; exit }')"
	CONTAINER_ID="$(hostname)"
	if [ -n "$COMPOSE_NETWORK" ]; then
		docker network connect "$COMPOSE_NETWORK" "$CONTAINER_ID" 2>/dev/null \
			&& echo "✓ Connected to compose network: $COMPOSE_NETWORK" \
			|| echo "ℹ Already connected to $COMPOSE_NETWORK (or connect failed)"
	fi
fi
