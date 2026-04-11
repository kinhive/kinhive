#!/usr/bin/env bash
set -euo pipefail

# Volumes may be created as root; fix ownership before pnpm tries to write into them.
sudo mkdir -p .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git
sudo chown -R 1000:1000 .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git

npm install -g npm@latest pnpm@10.33.0

pnpm install
pnpm exec husky install

# Install Superpowers via Copilot CLI
copilot plugin marketplace add obra/superpowers-marketplace >/dev/null 2>&1 || true
if ! copilot plugin list | grep -q 'superpowers@superpowers-marketplace'; then
	copilot plugin install superpowers@superpowers-marketplace
fi
echo "✓ Superpowers installed via Copilot CLI"

# Playwright OS deps are already baked into the Dockerfile; only install the browser binary here.
pnpm dlx playwright install chromium
pnpm dlx @playwright/mcp@latest --version
