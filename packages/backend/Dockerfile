# ── Build stage ──────────────────────────────────────────────────────────────
# Rust channel is pinned in rust-toolchain.toml at the repo root
FROM rust:slim AS builder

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
RUN mkdir -p packages/backend/src/bin \
    && echo 'fn main() {}' > packages/backend/src/main.rs \
    && echo 'pub fn dummy() {}' > packages/backend/src/lib.rs \
    && echo 'fn main() {}' > packages/backend/src/bin/health-probe.rs

RUN cargo build --release --manifest-path packages/backend/Cargo.toml \
    && rm -rf packages/backend/src

# Copy real source and rebuild (only application code, deps are cached)
COPY packages/backend/src packages/backend/src
COPY packages/backend/cedar packages/backend/cedar

RUN touch packages/backend/src/main.rs packages/backend/src/lib.rs \
    && cargo build --release --manifest-path packages/backend/Cargo.toml

# ── Runtime stage ─────────────────────────────────────────────────────────────
# distroless/cc is smaller than debian slim and includes glibc/libstdc++.
# debian13 matches the build host's glibc, so locally built binaries can be
# hot-patched straight into a running container (see scripts/hot-patch.sh).
FROM gcr.io/distroless/cc-debian13 AS runtime

WORKDIR /app

COPY --from=builder /app/target/release/backend-rs /usr/local/bin/backend-rs
COPY --from=builder /app/target/release/health-probe /usr/local/bin/health-probe

# The binary reads migrations from the compile-time CARGO_MANIFEST_DIR path.
COPY packages/backend/src/sql /app/packages/backend/src/sql

# Declare the Iroh data mount-point so Docker creates it on first run
VOLUME ["/data/iroh"]

ENV IROH_DATA_DIR=/data/iroh
ENV BACKEND_STATS_PORT=46815

EXPOSE 46815

CMD ["/usr/local/bin/backend-rs"]
