FROM mcr.microsoft.com/devcontainers/typescript-node:24-bookworm
USER root

# install Rust dependencies at image build time.
RUN sudo apt-get update && sudo apt-get install -y cmake clang libssl-dev pkg-config

# Install Playwright Chromium system dependencies at image build time.
# Baking these in avoids needing --with-deps on each container create, which is slow and requires root.
# keep playwright version in sync with package.json
RUN npx -y playwright@1.59.1 install-deps chromium
