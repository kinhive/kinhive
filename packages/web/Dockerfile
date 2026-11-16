# ── Build stage ──────────────────────────────────────────────────────────────
# Node version is pinned in .nvmrc at the repo root; pass --build-arg NODE_VERSION=$(cat .nvmrc)
ARG NODE_VERSION=26
FROM node:${NODE_VERSION}-slim AS builder

ENV PNPM_HOME=/pnpm
ENV PATH=$PNPM_HOME:$PATH

WORKDIR /app

# Node ships no corepack from v25 on, so pnpm is installed from npm at the
# version package.json pins. Reading the pin here keeps packageManager the
# single source of truth instead of repeating the version in this file.
COPY package.json ./
RUN npm install -g "pnpm@$(node -p 'require("./package.json").packageManager.replace(/^pnpm@/, "")')"

# Copy the remaining workspace manifests
COPY pnpm-lock.yaml pnpm-workspace.yaml ./
COPY packages/web/package.json packages/web/

# Install dependencies (frozen for reproducibility)
# --ignore-scripts prevents the root `prepare` lifecycle hook (lefthook install)
# from running, which would fail because there is no .git directory in the build image.
RUN pnpm install --frozen-lockfile --ignore-scripts

# Copy source and build static assets
COPY packages/web packages/web
COPY tsconfig.base.json turbo.json ./
RUN pnpm build:web

# The runtime file set, resolved once for both flavors: `pnpm deploy` writes the
# package's production dependency tree as real directories, while a plain copy of
# the workspace's node_modules would copy a symlink farm and land broken links.
RUN pnpm --filter @kinhive/web deploy --prod /out

# ── Test/dev runtime stage ────────────────────────────────────────────────────
# The compose-e2e rig (docker-compose.yml) builds this target: its healthchecks
# and `docker exec` probes need a shell and `node` on PATH, which the production
# base does not have.
ARG NODE_VERSION=26
FROM node:${NODE_VERSION}-slim AS runtime-dev

WORKDIR /app/packages/web

COPY --from=builder /out ./

ENV WEB_PORT=3000
ENV BACKEND_STATS_PORT=46815
ENV BACKEND_STATS_HOST=backend

EXPOSE 3000

# The base ships `node` (uid 1000): the server only reads what the build stage
# produced, and the port it binds is unprivileged
# (specs/deployment-security.md § "Container Runtime Identity").
USER node

CMD ["node", "src/server.mts"]

# ── Production runtime stage ─────────────────────────────────────────────────
# distroless/nodejs carries the node binary and nothing else — no shell, no
# package manager, no setuid binary — so code execution in the web server finds
# nothing to escalate with (specs/deployment-security.md § "Container Surface").
# The image's ENTRYPOINT is ["/nodejs/bin/node"], so compose's `command:` names
# the script alone; "node" as the first argument would exec
# `/nodejs/bin/node node src/server.mts` and fail.
#
# The file layout stays at /app/packages/web, the path the pre-distroless image
# used, so scripts/hot-patch.sh keeps replacing {src,public} in place.
FROM gcr.io/distroless/nodejs26-debian13:nonroot AS runtime

WORKDIR /app/packages/web

COPY --from=builder /out ./

ENV WEB_PORT=3000
ENV BACKEND_STATS_PORT=46815
ENV BACKEND_STATS_HOST=backend

EXPOSE 3000

CMD ["src/server.mts"]
