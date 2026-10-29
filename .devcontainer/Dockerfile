FROM mcr.microsoft.com/devcontainers/typescript-node:26-bookworm
USER root

# install Rust dependencies at image build time.
RUN sudo apt-get update && sudo apt-get install -y cmake clang libssl-dev pkg-config mold

# Install uv (Astral package/tool manager). uv lives in /usr/local/bin so it survives
# any user-home volume mount and is available to every shell from container start.
# uv is the canonical way to install LEANN's CLI + MCP server (Story 58).
RUN curl -LsSf https://astral.sh/uv/install.sh | env UV_INSTALL_DIR=/usr/local/bin INSTALLER_NO_MODIFY_PATH=1 sh \
    && uv --version

# Install Playwright Chromium system dependencies at image build time.
# Baking these in avoids needing --with-deps on each container create, which is slow and requires root.
# keep playwright version in sync with package.json
RUN npx -y playwright@1.64.1 install-deps chromium

# The Copilot CLI feature runs its own postStartCommand before this repo's
# post-start.sh, so its cache must be writable in the baked image.
RUN mkdir -p /home/node/.cache/copilot && chown -R node:node /home/node/.cache
