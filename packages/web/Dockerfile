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

# ── Runtime stage ─────────────────────────────────────────────────────────────
ARG NODE_VERSION=26
FROM node:${NODE_VERSION}-slim AS runtime

ENV PNPM_HOME=/pnpm
ENV PATH=$PNPM_HOME:$PATH

WORKDIR /app

# Same pinned install as the build stage; the runtime stage needs pnpm for the
# production-only dependency install below.
COPY package.json ./
RUN npm install -g "pnpm@$(node -p 'require("./package.json").packageManager.replace(/^pnpm@/, "")')"

# Copy workspace manifests for production install
COPY pnpm-lock.yaml pnpm-workspace.yaml ./
COPY packages/web/package.json packages/web/

# Install production dependencies only
# --ignore-scripts prevents the root `prepare` lifecycle hook (lefthook install)
# from running, which would fail because lefthook is a devDependency.
RUN pnpm install --frozen-lockfile --prod --ignore-scripts

# Copy server source and built frontend assets
COPY --from=builder /app/packages/web/src packages/web/src
COPY --from=builder /app/packages/web/public packages/web/public

ENV WEB_PORT=3000
ENV BACKEND_STATS_PORT=46815
ENV BACKEND_STATS_HOST=backend

EXPOSE 3000

# The base image ships `node` (uid 1000), so no useradd layer is needed. The
# server only reads what the stages above copied, and the port it binds is
# unprivileged (specs/deployment-security.md § "Container Runtime Identity").
USER node

WORKDIR /app/packages/web

CMD ["node", "src/server.mts"]
