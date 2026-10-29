# Dev Container Setup

This directory contains configuration for reproducible development environments using VS Code Dev Containers.

## Files

- **`devcontainer.json`** — Main container configuration (base image, features, volumes, lifecycle hooks)
- **`post-create.sh`** — Runs once when container is first created (install dependencies, Playwright, Agent CLI)
- **`post-start.sh`** — Runs each time container starts (Docker setup)

## Language Servers

Root `package.json` owns the npm-based language-server versions. `post-create.sh` installs them with `pnpm install` and then runs the remaining bootstrap steps:

- TypeScript/JavaScript: `typescript`, `typescript-language-server`
- TSRX/Ripple components: `@ripple-ts/language-server`; compiler type checks use the workspace `@tsrx/typescript-plugin` from `packages/web/tsconfig.json`
- JS/TS/JSON/CSS formatting and diagnostics: `@biomejs/biome`
- Markdown, YAML, and shell scripts: `marksman`, `yaml-language-server`, `bash-language-server`
- Rust: `rust-analyzer` via `rustup component add rust-analyzer`

## Persistent Volumes

Rebuild the devcontainer after changing `.devcontainer/devcontainer.json` or `post-create.sh`; the OpenCode session volumes and newly installed language servers are only guaranteed after a rebuild.

Eight named Docker volumes accelerate rebuild cycles and improve continuity:

| Volume                      | Mount Path                         | Purpose                                       |
| --------------------------- | ---------------------------------- | --------------------------------------------- |
| `kinhive-node-modules`   | `node_modules/`                    | pnpm package linking on every rebuild         |
| `kinhive-pnpm-store`     | `.pnpm-store/`                     | pnpm global store with cached packages v10    |
| `kinhive-turbo-cache`    | `.turbo/`                          | Turbo build system cache                      |
| `kinhive-shell-history`  | `/commandhistory/`                 | zsh command history across container restarts |
| `kinhive-cargo-registry` | `/usr/local/cargo/registry`        | Rust crate registry cache                     |
| `kinhive-cargo-git`      | `/usr/local/cargo/git`             | Rust git dependency cache                     |
| `kinhive-opencode-state` | `/home/node/.local/state/opencode` | OpenCode UI state and prompt history          |
| `kinhive-opencode-cache` | `/home/node/.cache/opencode`       | OpenCode plugin and runtime caches            |

The Copilot CLI cache at `/home/node/.cache/copilot` is created and owned by `node` in the Docker image because the Copilot feature's own `postStartCommand` runs before this repository's `post-start.sh`.

OpenCode user configuration is installed by dotfiles into `/home/node/.config/opencode`. The mounted OpenCode volumes only preserve state and cache directories across rebuilds.

**Why volumes matter**: Without them, every rebuild downloads all Node packages and Rust crates again, adding 5–10 minutes to setup time. Volumes are preserved across container stops/restarts and rebuilds.

## Fixing EACCES Permission Errors

If you see errors like:

```
EACCES: permission denied, mkdir '/workspaces/kinhive/.pnpm-store/v10'
```

**Root cause**: Docker volumes are created and owned by root by default. The app runs as the `node` user (UID 1000), causing permission conflicts.

**Solution**: `post-create.sh` transfers ownership before dependency installation:

```bash
sudo chown -R 1000:1000 .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git /home/node/.local/share/opencode /home/node/.local/state/opencode /home/node/.cache/opencode /home/node/.cache/copilot
```

If errors persist after rebuild:

1. Manually open a terminal in the container
2. Run: `sudo chown -R 1000:1000 /workspaces/kinhive/.pnpm-store /workspaces/kinhive/node_modules /home/node/.local/share/opencode /home/node/.local/state/opencode /home/node/.cache/opencode /home/node/.cache/copilot`
3. Retry your command (e.g., `pnpm install`)

## Playwright Agent CLI

The [Playwright Agent CLI](https://github.com/microsoft/playwright-cli) (`@playwright/cli`) is configured for agent-driven browser control **headless by default** inside the devcontainer:

- No host display server, X11 authorization, or host browser is required for normal use.
- The browser binary is installed by `post-create.sh` into the mounted Playwright cache at `/ms-playwright`.
- Coding agents invoke `playwright-cli` via shell (token-efficient, skill-based) rather than loading an MCP server.

Headed mode is an explicit opt-in per command for local debugging:

```bash
playwright-cli open <url> --headed
```

Headed mode uses the optional `/tmp/.X11-unix` bind mount from `devcontainer.json`; your host X server must authorize the container user separately.

## SPDD Tooling (openspdd)

The dev container auto-installs `openspdd` CLI on first creation (via `post-create.sh`). This provides SPDD commands (`/spdd-analysis`, `/spdd-reasons-canvas`, `/spdd-generate`, `/spdd-sync`, etc.) for structured prompt-driven development.

See: `.github/copilot-prompts/` for command templates and `spdd/` for artifacts.

## Building a Custom Docker Image

For faster container startup times, you can prebake the heavy dependencies into a custom Dockerfile:

```dockerfile
FROM mcr.microsoft.com/devcontainers/typescript-node:26-bookworm

# Install build dependencies once
RUN sudo apt-get update && \
    sudo apt-get install -y cmake clang libssl-dev pkg-config && \
    sudo apt-get clean
```

Then update `devcontainer.json`:

```json
"image": "./Dockerfile"  // instead of mcr.microsoft.com/...
```

This cuts post-create time from several minutes to ~30 seconds for the setup script.

## Troubleshooting

### Container takes too long to start

- First rebuild: expected (downloads base image, installs everything)
- Subsequent rebuilds: should use cached volumes
- Check: `docker volume ls | grep kinhive` to see if volumes exist

### X11 display not working

- Verify the Linux host has DISPLAY set: `echo $DISPLAY` in your host terminal
- Add to `.bashrc` or `.zshrc` on host if needed: `export DISPLAY=:0`
- Playwright will still work in headless mode if display unavailable

### pnpm install hangs

- Usually network issue or package registry down
- Try: `pnpm install --force`
- Check: `pnpm store path` and `ls -la /usr/local/cargo/registry` for permission issues
