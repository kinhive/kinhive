FROM mcr.microsoft.com/devcontainers/typescript-node:24-bookworm
USER root

# install Rust dependencies at image build time.
RUN sudo apt-get update && sudo apt-get install -y cmake clang libssl-dev pkg-config mold

# Install Playwright Chromium system dependencies at image build time.
# Baking these in avoids needing --with-deps on each container create, which is slow and requires root.
# keep playwright version in sync with package.json
RUN npx -y playwright@1.59.1 install-deps chromium

# The Copilot CLI feature runs its own postStartCommand before this repo's
# post-start.sh, so its cache must be writable in the baked image.
RUN mkdir -p /home/node/.cache/copilot && chown -R node:node /home/node/.cache
