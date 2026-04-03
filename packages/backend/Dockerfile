# ── Build stage ──────────────────────────────────────────────────────────────
FROM rust:1.87-slim AS builder

WORKDIR /app

# Install build dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Copy workspace manifests for dependency caching
COPY Cargo.toml Cargo.lock ./
COPY packages/backend/Cargo.toml packages/backend/Cargo.toml

# Create a dummy source file so cargo can cache dependencies
RUN mkdir -p packages/backend/src \
    && echo 'fn main() {}' > packages/backend/src/main.rs \
    && echo 'pub fn dummy() {}' > packages/backend/src/lib.rs

RUN cargo build --release --manifest-path packages/backend/Cargo.toml \
    && rm -rf packages/backend/src

# Copy real source and rebuild (only application code, deps are cached)
COPY packages/backend/src packages/backend/src

RUN touch packages/backend/src/main.rs packages/backend/src/lib.rs \
    && cargo build --release --manifest-path packages/backend/Cargo.toml

# ── Runtime stage ─────────────────────────────────────────────────────────────
FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=builder /app/target/release/backend-rs /usr/local/bin/backend-rs

# Data directory for Iroh storage
RUN mkdir -p /data/iroh

ENV IROH_DATA_DIR=/data/iroh
ENV BACKEND_STATS_PORT=46815
ENV kinhive_STRICT_AUTH=0

EXPOSE 46815

CMD ["backend-rs"]
