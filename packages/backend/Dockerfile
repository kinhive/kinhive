# ── Build stage ──────────────────────────────────────────────────────────────
# Rust channel is pinned in rust-toolchain.toml at the repo root
FROM rust:slim AS builder

WORKDIR /app

# Copy workspace manifests for dependency caching
COPY Cargo.toml Cargo.lock ./
COPY packages/backend/Cargo.toml packages/backend/Cargo.toml
COPY packages/protocol/Cargo.toml packages/protocol/Cargo.toml

# Create dummy source files so cargo can cache dependencies
RUN mkdir -p packages/backend/src/bin packages/protocol/src \
    && echo 'fn main() {}' > packages/backend/src/main.rs \
    && echo 'pub fn dummy() {}' > packages/backend/src/lib.rs \
    && echo 'fn main() {}' > packages/backend/src/bin/health-probe.rs \
    && echo 'pub fn dummy() {}' > packages/protocol/src/lib.rs

RUN cargo build --release --manifest-path packages/backend/Cargo.toml \
    && rm -rf packages/backend/src packages/protocol/src

# Copy real source and rebuild (only application code, deps are cached)
COPY packages/protocol/src packages/protocol/src
COPY packages/backend/src packages/backend/src
COPY packages/backend/cedar packages/backend/cedar

# Build identity. `ARG` alone is not in scope for `cargo build`, so the value
# reaches the binary's compile-time `option_env!("KINHIVE_BUILD_SHA")` only
# through an exported `ENV`. A build without the argument reports `dev`.
ARG KINHIVE_BUILD_SHA=dev
ENV KINHIVE_BUILD_SHA=${KINHIVE_BUILD_SHA}

RUN touch packages/protocol/src/lib.rs packages/backend/src/main.rs packages/backend/src/lib.rs \
    && cargo build --release --manifest-path packages/backend/Cargo.toml

# ── Test/dev runtime stage ────────────────────────────────────────────────────
# The compose-e2e rig (docker-compose.yml) builds this target: `debug-nonroot` is
# the same cc-debian13 base with a busybox shell, so a test can `docker exec` into
# the container instead of only probing it over the network.
FROM gcr.io/distroless/cc-debian13:debug-nonroot AS runtime-dev

WORKDIR /app

COPY --from=builder /app/target/release/kinhive-backend /usr/local/bin/kinhive-backend
COPY --from=builder /app/target/release/health-probe /usr/local/bin/health-probe
COPY packages/backend/src/sql /app/packages/backend/src/sql

ENV IROH_DATA_DIR=/data/iroh
ENV BACKEND_STATS_PORT=46815

EXPOSE 46815

# The debug base ships `ENTRYPOINT ["/busybox/sh"]`; without this reset the
# container executes the ELF binary as a shell script and exits 2.
ENTRYPOINT []

CMD ["/usr/local/bin/kinhive-backend"]

# ── Production runtime stage ─────────────────────────────────────────────────
# distroless/cc is smaller than debian slim and includes glibc/libstdc++.
# debian13 matches the build host's glibc, so a locally built binary runs on this
# base; scripts/hot-patch.sh builds that binary into an image FROM this stage's
# release digest rather than writing into a running container.
# The `nonroot` tag is the same base with `USER 65532:65532`: the node's identity
# key, event store and blobs are reachable from this process, so it must not run
# as uid 0 (specs/deployment-security.md § "Container Runtime Identity"). Ports
# 20123/udp and 46815/tcp are unprivileged, and every path the process reads is
# world-readable, so no capability is needed.
FROM gcr.io/distroless/cc-debian13:nonroot AS runtime

WORKDIR /app

COPY --from=builder /app/target/release/kinhive-backend /usr/local/bin/kinhive-backend
COPY --from=builder /app/target/release/health-probe /usr/local/bin/health-probe

# The binary reads migrations from the compile-time CARGO_MANIFEST_DIR path.
COPY packages/backend/src/sql /app/packages/backend/src/sql

# The deployment mounts the `backend-data` volume at /data/iroh; the backend
# keeps its event store, blobs and node identity there. No VOLUME instruction:
# an image-declared volume at that path becomes an anonymous volume whenever a
# deployment mounts the parent directory instead (docs/10-deployment.md
# § Data volume).
ENV IROH_DATA_DIR=/data/iroh
ENV BACKEND_STATS_PORT=46815

EXPOSE 46815

CMD ["/usr/local/bin/kinhive-backend"]
