# ── Build stage ──────────────────────────────────────────────────────────────
# Node version is pinned in .nvmrc at the repo root; pass --build-arg NODE_VERSION=$(cat .nvmrc)
ARG NODE_VERSION=24
FROM node:${NODE_VERSION}-slim AS builder

ENV PNPM_HOME=/pnpm
ENV PATH=$PNPM_HOME:$PATH

RUN corepack enable

WORKDIR /app

# Copy workspace manifests
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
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
ARG NODE_VERSION=24
FROM node:${NODE_VERSION}-slim AS runtime

ENV PNPM_HOME=/pnpm
ENV PATH=$PNPM_HOME:$PATH

RUN corepack enable

WORKDIR /app

# Copy workspace manifests for production install
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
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

WORKDIR /app/packages/web

CMD ["node", "--experimental-transform-types", "src/server.mts"]
