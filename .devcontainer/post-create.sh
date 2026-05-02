#!/usr/bin/env bash
set -euo pipefail

# Volumes may be created as root; fix ownership before pnpm tries to write into them.
sudo mkdir -p .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git
sudo chown -R 1000:1000 .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git

npm install -g npm@latest pnpm@10.33.0

pnpm install
pnpm exec husky install

# Install openspdd CLI for Structured Prompt-Driven Development
if ! command -v openspdd &> /dev/null; then
	SPDD_VERSION="0.4.13"
	curl -sL -o /tmp/openspdd.tar.gz "https://github.com/gszhangwei/open-spdd/releases/download/v${SPDD_VERSION}/openspdd_${SPDD_VERSION}_linux_amd64.tar.gz"
	tar xzf /tmp/openspdd.tar.gz -C /tmp
	sudo mv /tmp/openspdd /usr/local/bin/openspdd
	rm -f /tmp/openspdd.tar.gz
fi
echo "✓ openspdd $(openspdd -v 2>/dev/null || echo 'installed') available"

# Playwright OS deps are already baked into the Dockerfile; only install the browser binary here.
pnpm dlx playwright install chromium
pnpm dlx @playwright/mcp@latest --version
