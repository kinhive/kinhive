FROM mcr.microsoft.com/devcontainers/typescript-node:26-bookworm
USER root

# install Rust dependencies at image build time.
RUN sudo apt-get update && sudo apt-get install -y cmake clang libssl-dev pkg-config mold

# Install Playwright Chromium system dependencies at image build time.
# Baking these in avoids needing --with-deps on each container create, which is slow and requires root.
# keep playwright version in sync with package.json
RUN npx -y playwright@1.64.1 install-deps chromium

# Install the pinned pnpm instead of inheriting whatever the base image ships.
# The version must equal `packageManager` in the repo-root package.json;
# scripts/check-image-pins.sh fails the gate when the two disagree.
ARG PNPM_VERSION=12.30.1
RUN npm install -g "pnpm@${PNPM_VERSION}" && pnpm --version

# The Copilot CLI feature runs its own postStartCommand before this repo's
# post-start.sh, so its cache must be writable in the baked image.
RUN mkdir -p /home/node/.cache/copilot && chown -R node:node /home/node/.cache
