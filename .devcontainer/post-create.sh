#!/usr/bin/env bash
set -euo pipefail

# Volumes may be created as root; fix ownership before pnpm tries to write into them.
bash "$(dirname "$0")/fix-volume-ownership.sh"

rustup component add rust-analyzer

# cargo-nextest is the canonical backend test runner (all `pnpm test:backend*`
# scripts and the lefthook pre-commit unit gate depend on it).
if ! command -v cargo-nextest &> /dev/null; then
	NEXTEST_VERSION="0.9.148"
	NEXTEST_SHA256="223ba936714cc861a9cdedad5a8eb664dfdd69d6fbdf6cea6aa8184f523290dc"
	curl -fsSL -o /tmp/nextest.tar.gz "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-${NEXTEST_VERSION}/cargo-nextest-${NEXTEST_VERSION}-x86_64-unknown-linux-gnu.tar.gz"
	printf '%s  %s\n' "$NEXTEST_SHA256" /tmp/nextest.tar.gz | sha256sum -c -
	tar xzf /tmp/nextest.tar.gz -C /tmp
	sudo install -m 0755 /tmp/cargo-nextest /usr/local/bin/cargo-nextest
	rm -f /tmp/nextest.tar.gz /tmp/cargo-nextest
fi

if ! command -v marksman &> /dev/null; then
	MARKSMAN_VERSION="2026-02-08"
	MARKSMAN_SHA256="be5098e8213219269c47fc0d916a66fa31ce0602ec967475c722260aabf26087"
	curl -fsSL -o /tmp/marksman "https://github.com/artempyanykh/marksman/releases/download/${MARKSMAN_VERSION}/marksman-linux-x64"
	printf '%s  %s\n' "$MARKSMAN_SHA256" /tmp/marksman | sha256sum -c -
	sudo install -m 0755 /tmp/marksman /usr/local/bin/marksman
	rm -f /tmp/marksman
fi

pnpm install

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

# ── sccache (shared Rust compilation cache) ───────────────────────────────────
# RUSTC_WRAPPER=sccache is set in devcontainer.json remoteEnv; the cache lives in
# the persistent kinhive-sccache volume so rebuilds and other machines hit it.
if ! command -v sccache &> /dev/null; then
	SCCACHE_VERSION="0.18.0"
	SCCACHE_SHA256="45f1447fbe231e3037bde351ef70677dd212216c8d62ae7ca409fecc4d6acc89"
	curl -fsSL -o /tmp/sccache.tar.gz "https://github.com/mozilla/sccache/releases/download/v${SCCACHE_VERSION}/sccache-v${SCCACHE_VERSION}-x86_64-unknown-linux-musl.tar.gz"
	printf '%s  %s\n' "$SCCACHE_SHA256" /tmp/sccache.tar.gz | sha256sum -c -
	tar xzf /tmp/sccache.tar.gz -C /tmp
	sudo install -m 0755 /tmp/sccache-*/sccache /usr/local/bin/sccache
	rm -f /tmp/sccache.tar.gz
fi
echo "✓ sccache $(sccache --version 2>/dev/null | head -1) available"

# Playwright OS deps are already baked into the Dockerfile; only install the browser binary here.
pnpm exec playwright install chromium
pnpm exec playwright-cli --version
