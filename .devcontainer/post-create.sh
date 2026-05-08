#!/usr/bin/env bash
set -euo pipefail

# Volumes may be created as root; fix ownership before pnpm tries to write into them.
sudo mkdir -p .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git /home/node/.local/share/opencode /home/node/.local/state/opencode /home/node/.cache/opencode /home/node/.local/share/pnpm
sudo chown -R 1000:1000 .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git /home/node/.local/share/opencode /home/node/.local/state/opencode /home/node/.cache/opencode /home/node/.local/share/pnpm

rustup component add rust-analyzer

if ! command -v marksman &> /dev/null; then
	MARKSMAN_VERSION="2026-02-08"
	MARKSMAN_SHA256="be5098e8213219269c47fc0d916a66fa31ce0602ec967475c722260aabf26087"
	curl -fsSL -o /tmp/marksman "https://github.com/artempyanykh/marksman/releases/download/${MARKSMAN_VERSION}/marksman-linux-x64"
	printf '%s  %s\n' "$MARKSMAN_SHA256" /tmp/marksman | sha256sum -c -
	sudo install -m 0755 /tmp/marksman /usr/local/bin/marksman
	rm -f /tmp/marksman
fi

pnpm install
pnpm exec husky

# Install openspdd CLI for Structured Prompt-Driven Development
if ! command -v openspdd &> /dev/null; then
	SPDD_VERSION="0.4.15"
	SPDD_SHA256="88007e4a3ad44ee70d0aa4f24ca499a985603ed8713faadc377ebca1eded1f50"
	curl -fsSL -o /tmp/openspdd.tar.gz "https://github.com/gszhangwei/open-spdd/releases/download/v${SPDD_VERSION}/openspdd_${SPDD_VERSION}_linux_amd64.tar.gz"
	printf '%s  %s\n' "$SPDD_SHA256" /tmp/openspdd.tar.gz | sha256sum -c -
	tar xzf /tmp/openspdd.tar.gz -C /tmp
	sudo mv /tmp/openspdd /usr/local/bin/openspdd
	rm -f /tmp/openspdd.tar.gz
fi
echo "✓ openspdd $(openspdd -v 2>/dev/null || echo 'installed') available"

# Playwright OS deps are already baked into the Dockerfile; only install the browser binary here.
pnpm exec playwright install chromium
pnpm exec playwright-mcp --version
