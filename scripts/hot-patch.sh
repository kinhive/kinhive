#!/usr/bin/env bash
# Build Kinhive's backend + web locally and deploy both to the VPS hosts as
# images — a complete app deploy that never pulls a GHCR image. It is the
# repository's primary deploy path while CI image publishing is unavailable.
#
# The production stack runs on a read-only root filesystem
# (specs/deployment-security.md § "Container Surface", CONTAINER-003), so a
# deploy cannot write the binary into a running container. Instead the host
# builds one image per service on top of the release it records — the digest in
# deploy-state.json, or a digest in .env — plus the artifacts built here, records
# the new image IDs in .env and recreates the stack with `docker compose up -d`.
# The base stays the released image, so the entrypoint, the healthcheck and the
# base's library set do not depend on this script.
#
# The reverse proxy (Caddy) is perimeter infra and stays with the Ansible
# playbook — this script deploys the app behind it.
#
# Usage:
#   scripts/hot-patch.sh <host> [<host> ...]
#   scripts/hot-patch.sh all
#   scripts/hot-patch.sh --local <deployment dir>
#
#   <host> is either an alias from the PRIVATE inventory (default
#   <private-inventory>, override with MIKRUS_INVENTORY) or an explicit
#   user@host:port target. Host data never belongs in this repository.
#   Inventory aliases require ansible-inventory on PATH (same host as the
#   deploy playbook).
#   `--local` runs the host side against a deployment directory on this machine
#   (no ssh): it is how the loop is exercised without a live host.
#
# Key: MIKRUS_KEY (default <deploy-key>).
# Deployment directory on the host: HOTPATCH_DEPLOY_DIR (default /opt/kinhive).
# Host-side knobs forwarded when set: KINHIVE_COMPOSE_FILE, KINHIVE_DOCKER,
# KINHIVE_ALLOW_TAG_BASE — see scripts/hot-patch-remote.sh for their meaning.
#
# The containers must already run from a released image (bootstrap a fresh host
# once via the Ansible playbook): the recorded digest is the base of both images.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INVENTORY="${MIKRUS_INVENTORY:-<private-inventory>}"
KEY="${MIKRUS_KEY:-<deploy-key>}"
DEPLOY_DIR="${HOTPATCH_DEPLOY_DIR:-/opt/kinhive}"
LOCAL_DEPLOY_DIR=""

# Static musl binary by default: runs on any container base regardless of its
# glibc. Requires `rustup target add x86_64-unknown-linux-musl` and a musl-gcc
# wrapper (see docs/10-deployment.md). Set HOTPATCH_TARGET=gnu for a libc-linked
# build.
TARGET="${HOTPATCH_TARGET:-x86_64-unknown-linux-musl}"
MUSL_CC="${MUSL_CC:-$HOME/.local/bin/musl-gcc}"

# Light release profile by default — full codegen OOMs on memory-constrained
# machines. Override the CARGO_PROFILE_RELEASE_* variables for a fat binary.
export CARGO_PROFILE_RELEASE_OPT_LEVEL="${CARGO_PROFILE_RELEASE_OPT_LEVEL:-0}"
export CARGO_PROFILE_RELEASE_DEBUG="${CARGO_PROFILE_RELEASE_DEBUG:-line-tables-only}"
export CARGO_PROFILE_RELEASE_LTO="${CARGO_PROFILE_RELEASE_LTO:-off}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

# The commit the artifacts are built from. The binary reports it through
# /api/nodeInfo; the image records it in its tag.
BUILD_SHA="${KINHIVE_BUILD_SHA:-$(git -C "$REPO_ROOT" rev-parse HEAD)}"

# The backend resolves SQL migrations through the CARGO_MANIFEST_DIR it was
# compiled with, so the image has to carry them at that exact path.
MIGRATIONS_DEST="$(cd "$REPO_ROOT/packages/backend" && pwd)/src/sql/migrations"

STAGE=""

inventory_hosts() {
    ansible-inventory -i "$INVENTORY" --list \
        | python3 -c 'import json,sys; print("\n".join(json.load(sys.stdin)["_meta"]["hostvars"]))'
}

resolve_target() {
    local name="$1"
    if [[ "$name" == *@* ]]; then
        echo "$name"
        return
    fi
    ansible-inventory -i "$INVENTORY" --host "$name" | python3 -c '
import json, sys
hv = json.load(sys.stdin)
host = hv.get("ansible_host")
port = hv.get("ansible_port")
user = hv.get("ansible_user", "root")
if not host or not isinstance(port, int):
    sys.exit("inventory entry incomplete: need ansible_host + numeric ansible_port")
print(f"{user}@{host}:{port}")'
}

target_parts() {
    T_USER="${1%@*}"
    T_HOST="${1#*@}"; T_HOST="${T_HOST%%:*}"
    T_PORT="${1##*:}"
}

build_backend() {
    local target_flag="" bin
    if [ "$TARGET" = gnu ]; then
        bin="$REPO_ROOT/target/release/kinhive-backend"
    else
        target_flag="--target $TARGET"
        bin="$REPO_ROOT/target/$TARGET/release/kinhive-backend"
        export CC_x86_64_unknown_linux_musl="${CC_x86_64_unknown_linux_musl:-$MUSL_CC}"
        export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="${CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER:-$MUSL_CC}"
    fi
    # option_env! is not part of cargo's fingerprint, so a binary built before
    # the variable was set would be reused and keep reporting `dev`.
    export KINHIVE_BUILD_SHA="$BUILD_SHA"
    echo "==> building kinhive-backend (release, ${TARGET}, ${BUILD_SHA:0:12})"
    # shellcheck disable=SC2086
    nice -n 19 ionice -c 3 cargo build --release $target_flag \
        --manifest-path "$REPO_ROOT/packages/backend/Cargo.toml" 2>&1 | tail -2
    if ! grep -q "$BUILD_SHA" "$bin" 2>/dev/null; then
        touch "$REPO_ROOT/packages/backend/src/build_info.rs"
        # shellcheck disable=SC2086
        nice -n 19 ionice -c 3 cargo build --release $target_flag \
            --manifest-path "$REPO_ROOT/packages/backend/Cargo.toml" 2>&1 | tail -2
    fi
    BIN="$bin"
    [ -x "$BIN" ] || { echo "FAIL: build produced no $BIN"; exit 1; }
    if ! grep -q "$BUILD_SHA" "$BIN"; then
        echo "FAIL: $BIN does not carry the build stamp $BUILD_SHA"
        exit 1
    fi
    if [ "$TARGET" != gnu ] && ! ldd "$BIN" 2>&1 | grep -qE 'not a dynamic executable|statically linked'; then
        echo "FAIL: $BIN is dynamic — the musl toolchain did not produce a static binary"; exit 1
    fi
}

build_web() {
    echo "==> building web (vite)"
    ( cd "$REPO_ROOT" && nice -n 19 ionice -c 3 pnpm build:web ) 2>&1 | tail -3
    DIST="$REPO_ROOT/packages/web/public/dist"
    if [ ! -d "$DIST" ] || [ -z "$(ls -A "$DIST" 2>/dev/null)" ]; then
        echo "FAIL: web build produced no assets in $DIST"; exit 1
    fi
}

stage_artifacts() {
    STAGE="$(mktemp -d)"
    mkdir -p "$STAGE/backend/sql" "$STAGE/web"
    cp "$BIN" "$STAGE/backend/kinhive-backend"
    cp -r "$REPO_ROOT/packages/backend/src/sql/migrations" "$STAGE/backend/sql/"
    cp -r "$REPO_ROOT/packages/web/src" "$REPO_ROOT/packages/web/public" "$STAGE/web/"
}

push_stage() { # <target> — copy the staged artifacts into the host's temp dir
    target_parts "$1"
    tar -C "$STAGE" -cf - . \
        | ssh -o BatchMode=yes -o ConnectTimeout=12 -p "$T_PORT" -i "$KEY" "$T_USER@$T_HOST" \
            'rm -rf /tmp/kinhive-hotpatch && mkdir -p /tmp/kinhive-hotpatch && tar -C /tmp/kinhive-hotpatch -xf -'
}

run_remote() { # <target> — the host side, streamed so the host needs no checkout
    target_parts "$1"
    {
        printf 'KINHIVE_HOTPATCH_STAGE=%q\n' /tmp/kinhive-hotpatch
        printf 'KINHIVE_BUILD_SHA=%q\n' "$BUILD_SHA"
        printf 'KINHIVE_MIGRATIONS_DEST=%q\n' "$MIGRATIONS_DEST"
        printf 'KINHIVE_DEPLOY_DIR=%q\n' "$DEPLOY_DIR"
        local knob
        for knob in KINHIVE_COMPOSE_FILE KINHIVE_DOCKER KINHIVE_ALLOW_TAG_BASE; do
            [ -n "${!knob:-}" ] && printf '%s=%q\n' "$knob" "${!knob}"
        done
        cat "$REPO_ROOT/scripts/hot-patch-remote.sh"
    } | ssh -o BatchMode=yes -o ConnectTimeout=12 -p "$T_PORT" -i "$KEY" "$T_USER@$T_HOST" 'bash -s'
}

patch_host() {
    echo "==> patching $1"
    push_stage "$1"
    run_remote "$1"
}

patch_local() {
    echo "==> patching the local deployment $LOCAL_DEPLOY_DIR"
    KINHIVE_HOTPATCH_STAGE="$STAGE" \
        KINHIVE_BUILD_SHA="$BUILD_SHA" \
        KINHIVE_MIGRATIONS_DEST="$MIGRATIONS_DEST" \
        KINHIVE_DEPLOY_DIR="$LOCAL_DEPLOY_DIR" \
        KINHIVE_COMPOSE_FILE="${KINHIVE_COMPOSE_FILE:-}" \
        KINHIVE_DOCKER="${KINHIVE_DOCKER:-}" \
        KINHIVE_ALLOW_TAG_BASE="${KINHIVE_ALLOW_TAG_BASE:-}" \
        bash "$REPO_ROOT/scripts/hot-patch-remote.sh"
}

main() {
    if [ "${1:-}" = --local ]; then
        LOCAL_DEPLOY_DIR="${2:?--local needs a deployment directory}"
        shift 2
    fi
    [ $# -ge 1 ] || [ -n "$LOCAL_DEPLOY_DIR" ] || {
        echo "usage: $0 <host|user@host:port|all> [...] | --local <deployment dir>"
        exit 1
    }
    build_backend
    build_web
    stage_artifacts
    trap 'rm -rf "$STAGE"' EXIT
    if [ -n "$LOCAL_DEPLOY_DIR" ]; then
        patch_local
    else
        local targets=()
        if [ "$1" = all ]; then
            mapfile -t targets < <(inventory_hosts)
        else
            targets=("$@")
        fi
        [ ${#targets[@]} -gt 0 ] || { echo "no hosts resolved"; exit 1; }
        for t in "${targets[@]}"; do
            patch_host "$(resolve_target "$t")"
        done
    fi
    echo "==> all done (deployed as images built on the host, no GHCR pull)"
}

main "$@"
