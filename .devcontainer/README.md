# Dev Container Setup

This directory contains configuration for reproducible development environments using VS Code Dev Containers.

## Files

- **`devcontainer.json`** — Main container configuration (base image, features, volumes, lifecycle hooks)
- **`post-create.sh`** — Runs once when container is first created (install dependencies, Playwright, MCP CLI)
- **`post-start.sh`** — Runs each time container starts (fix volume ownership, Docker setup)

## Language Servers

Root `package.json` owns the npm-based language-server versions. `post-create.sh` installs them with `pnpm install` and then runs the remaining bootstrap steps:

- TypeScript/JavaScript: `typescript`, `typescript-language-server`
- TSRX/Ripple components: `@ripple-ts/language-server`; compiler type checks use the workspace `@tsrx/typescript-plugin` from `packages/web/tsconfig.json`
- JS/TS/JSON/CSS formatting and diagnostics: `@biomejs/biome`
- Markdown, YAML, and shell scripts: `marksman`, `yaml-language-server`, `bash-language-server`
- Rust: `rust-analyzer` via `rustup component add rust-analyzer`

## Persistent Volumes

Rebuild the devcontainer after changing `.devcontainer/devcontainer.json` or `post-create.sh`; the OpenCode session volumes and newly installed language servers are only guaranteed after a rebuild.

Ten named Docker volumes accelerate rebuild cycles and improve continuity:

| Volume                       | Mount Path                         | Purpose                                       |
| ---------------------------- | ---------------------------------- | --------------------------------------------- |
| `kinhive-node-modules`    | `node_modules/`                    | pnpm package linking on every rebuild         |
| `kinhive-pnpm-store`      | `.pnpm-store/`                     | pnpm global store with cached packages v10    |
| `kinhive-turbo-cache`     | `.turbo/`                          | Turbo build system cache                      |
| `kinhive-shell-history`   | `/commandhistory/`                 | zsh command history across container restarts |
| `kinhive-cargo-registry`  | `/usr/local/cargo/registry`        | Rust crate registry cache                     |
| `kinhive-cargo-git`       | `/usr/local/cargo/git`             | Rust git dependency cache                     |
| `kinhive-opencode-config` | `/home/node/.config/opencode`      | OpenCode user configuration                   |
| `kinhive-opencode-data`   | `/home/node/.local/share/opencode` | OpenCode sessions, messages, auth, logs       |
| `kinhive-opencode-state`  | `/home/node/.local/state/opencode` | OpenCode UI state and prompt history          |
| `kinhive-opencode-cache`  | `/home/node/.cache/opencode`       | OpenCode plugin and runtime caches            |

OpenCode data volumes can include session transcripts, tool logs, and auth state. Treat these Docker volumes as local developer state and do not export or share them.

**Why volumes matter**: Without them, every rebuild downloads all Node packages and Rust crates again, adding 5–10 minutes to setup time. Volumes are preserved across container stops/restarts and rebuilds.

## Fixing EACCES Permission Errors

If you see errors like:

```
EACCES: permission denied, mkdir '/workspaces/kinhive/.pnpm-store/v10'
```

**Root cause**: Docker volumes are created and owned by root by default. The app runs as the `node` user (UID 1000), causing permission conflicts.

**Solution**: `post-start.sh` automatically transfers ownership:

```bash
sudo chown -R 1000:1000 .pnpm-store node_modules .turbo /commandhistory /usr/local/cargo/registry /usr/local/cargo/git /home/node/.config/opencode /home/node/.local/share/opencode /home/node/.local/state/opencode /home/node/.cache/opencode
```

If errors persist after rebuild:

1. Manually open a terminal in the container
2. Run: `sudo chown -R 1000:1000 /workspaces/kinhive/.pnpm-store /workspaces/kinhive/node_modules /home/node/.config/opencode /home/node/.local/share/opencode /home/node/.local/state/opencode /home/node/.cache/opencode`
3. Retry your command (e.g., `pnpm install`)

## Playwright MCP

Playwright is configured to run in **display-aware mode**:

- If your host has a DISPLAY environment variable and X11 socket (`/tmp/.X11-unix`), Playwright launches in headed mode (visible browser window)
- Otherwise, it falls back to headless mode automatically

This works on:

- **X11 sessions** (traditional Linux desktop)
- **CachyOS with manual DISPLAY export**
- **Wayland** (falls back to headless gracefully)

If you need to force headless mode, edit the MCP args in `devcontainer.json` line 46–50.

## SPDD Tooling (openspdd)

The dev container auto-installs `openspdd` CLI on first creation (via `post-create.sh`). This provides SPDD commands (`/spdd-analysis`, `/spdd-reasons-canvas`, `/spdd-generate`, `/spdd-sync`, etc.) for structured prompt-driven development.

See: `.github/copilot-prompts/` for command templates and `spdd/` for artifacts.

## Building a Custom Docker Image

For faster container startup times, you can prebake the heavy dependencies into a custom Dockerfile:

```dockerfile
FROM mcr.microsoft.com/devcontainers/typescript-node:24-bookworm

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
