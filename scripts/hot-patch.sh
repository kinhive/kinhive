#!/usr/bin/env bash
# Build Kinhive's backend + web locally and deploy both straight into the
# running containers on the VPS hosts — a complete app deploy that never pulls
# a GHCR image. Use when CI image publishing is unavailable (Actions minutes
# exhausted) and the app has to ship from this machine.
#
# The backend ships as a static musl binary and the web as its built static
# assets plus TS server source; each is copied into its already-running
# container (docker cp), restarted, and health-checked. The reverse proxy
# (Caddy) is perimeter infra and stays with the Ansible playbook — this script
# deploys the app behind it.
#
# Usage:
#   scripts/hot-patch.sh <host> [<host> ...]
#   scripts/hot-patch.sh all
#
#   <host> is either an alias from the PRIVATE inventory (default
#   <private-inventory>, override with MIKRUS_INVENTORY) or an explicit
#   user@host:port target. Host data never belongs in this repository.
#   Inventory aliases require ansible-inventory on PATH (same host as the
#   deploy playbook).
#
# Key: MIKRUS_KEY (default <deploy-key>).
#
# The containers must already run (bootstrap a fresh host once via the Ansible
# playbook). Because this deploy never runs `compose pull`, an injected container
# keeps the shipped code across restarts.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INVENTORY="${MIKRUS_INVENTORY:-<private-inventory>}"
KEY="${MIKRUS_KEY:-<deploy-key>}"
BACKEND_CONTAINER_FILTER="${HOTPATCH_BACKEND_CONTAINER:-kinhive-backend}"
WEB_CONTAINER_FILTER="${HOTPATCH_WEB_CONTAINER:-kinhive-web}"
API_CHECK_PORT="${HOTPATCH_API_PORT:-46815}"
WEB_CHECK_PORT="${HOTPATCH_WEB_PORT:-3000}"

# Static musl binary by default: runs in any container regardless of its glibc.
# Requires `rustup target add x86_64-unknown-linux-musl` and a musl-gcc wrapper
# (see docs/10-deployment.md). Set HOTPATCH_TARGET=gnu for a libc-linked build.
TARGET="${HOTPATCH_TARGET:-x86_64-unknown-linux-musl}"
MUSL_CC="${MUSL_CC:-$HOME/.local/bin/musl-gcc}"

# Light release profile by default — full codegen OOMs on memory-constrained
# machines. Override the CARGO_PROFILE_RELEASE_* variables for a fat binary.
export CARGO_PROFILE_RELEASE_OPT_LEVEL="${CARGO_PROFILE_RELEASE_OPT_LEVEL:-0}"
export CARGO_PROFILE_RELEASE_DEBUG="${CARGO_PROFILE_RELEASE_DEBUG:-line-tables-only}"
export CARGO_PROFILE_RELEASE_LTO="${CARGO_PROFILE_RELEASE_LTO:-off}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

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
    echo "==> building kinhive-backend (release, ${TARGET})"
    # shellcheck disable=SC2086
    nice -n 19 ionice -c 3 cargo build --release $target_flag \
        --manifest-path "$REPO_ROOT/packages/backend/Cargo.toml" 2>&1 | tail -2
    BIN="$bin"
    [ -x "$BIN" ] || { echo "FAIL: build produced no $BIN"; exit 1; }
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

ship_backend() {
    local target="$1"
    target_parts "$target"
    echo "==> shipping backend to $target"
    scp -q -o BatchMode=yes -o ConnectTimeout=12 -P "$T_PORT" -i "$KEY" \
        "$BIN" "$T_USER@$T_HOST:/tmp/kinhive-backend.hotpatch"
    # The binary resolves SQL migrations via its build-time CARGO_MANIFEST_DIR
    # path, so ship them under that exact path. `docker cp -` extracts a tar
    # stream and creates missing parent directories.
    local stage
    stage="$(mktemp -d)"
    mkdir -p "$stage$REPO_ROOT/packages/backend/src/sql"
    cp -r "$REPO_ROOT/packages/backend/src/sql/migrations" "$stage$REPO_ROOT/packages/backend/src/sql/"
    tar -C "$stage" -cf - "${REPO_ROOT#/}/packages/backend/src/sql/migrations" \
        | ssh -o BatchMode=yes -o ConnectTimeout=12 -p "$T_PORT" -i "$KEY" "$T_USER@$T_HOST" \
            "docker cp - \$(docker ps -q --filter name=$BACKEND_CONTAINER_FILTER | head -1):/"
    rm -rf "$stage"
    ssh -o BatchMode=yes -o ConnectTimeout=12 -p "$T_PORT" -i "$KEY" "$T_USER@$T_HOST" \
        BACKEND_CONTAINER_FILTER="$BACKEND_CONTAINER_FILTER" API_CHECK_PORT="$API_CHECK_PORT" WEB_CHECK_PORT="$WEB_CHECK_PORT" 'bash -s' <<'REMOTE'
set -euo pipefail
CTR=$(docker ps -q --filter "name=$BACKEND_CONTAINER_FILTER" | head -1)
[ -n "$CTR" ] || { echo "FAIL: no running backend container matching $BACKEND_CONTAINER_FILTER"; exit 1; }
# The container CMD names the binary to replace: a container started from an
# image published before the crate rename still runs the old path.
BIN_PATH=""
cmd=$(docker inspect -f '{{range .Config.Cmd}}{{println .}}{{end}}' "$CTR" 2>/dev/null | head -1) || true
case "$cmd" in
    /*) if docker cp "$CTR:$cmd" - >/dev/null 2>&1; then BIN_PATH="$cmd"; fi ;;
esac
if [ -z "$BIN_PATH" ]; then
    for candidate in /usr/local/bin/kinhive-backend /usr/local/bin/backend-rs; do
        if docker cp "$CTR:$candidate" - >/dev/null 2>&1; then BIN_PATH="$candidate"; break; fi
    done
fi
[ -n "$BIN_PATH" ] || { echo "FAIL: no backend binary found in $CTR"; exit 1; }
docker cp /tmp/kinhive-backend.hotpatch "$CTR:$BIN_PATH"
rm -f /tmp/kinhive-backend.hotpatch
docker restart "$CTR" >/dev/null
ok=""
# The API port is published to the host only on the pre-bridge topology; on the
# bridge network the backend listens inside the compose network, so the web
# container's published port is the host-reachable path to /api.
for _ in $(seq 1 30); do
    sleep 2
    for port in "$API_CHECK_PORT" "$WEB_CHECK_PORT"; do
        # 200 (no gate) and 401 (admin-token gate on) are both healthy.
        code=$(curl -s -o /dev/null -w '%{http_code}' "localhost:$port/api/nodeInfo" || true)
        case "$code" in
            2*|3*|4*) ok=1; break 2 ;;
        esac
    done
done
if [ -n "$ok" ]; then
    echo "OK: backend responds on /api/nodeInfo"
else
    echo "FAIL: backend does not respond after restart"
    docker logs --since 2m "$CTR" | tail -5
    exit 1
fi
REMOTE
}

ship_web() {
    local target="$1"
    target_parts "$target"
    echo "==> shipping web to $target"
    # The web container runs the TS server from src/ and serves the vite bundle
    # from public/dist; both live under its WORKDIR (/app/packages/web). Shipping
    # app/packages/web/{src,public} into / recreates that layout without touching
    # node_modules. `docker cp -` extraction creates the full hierarchy.
    local stage
    stage="$(mktemp -d)"
    mkdir -p "$stage/app/packages/web"
    cp -r "$REPO_ROOT/packages/web/src" "$stage/app/packages/web/src"
    cp -r "$REPO_ROOT/packages/web/public" "$stage/app/packages/web/public"
    tar -C "$stage" -cf - app \
        | ssh -o BatchMode=yes -o ConnectTimeout=12 -p "$T_PORT" -i "$KEY" "$T_USER@$T_HOST" \
            "docker cp - \$(docker ps -q --filter name=$WEB_CONTAINER_FILTER | head -1):/"
    rm -rf "$stage"
    ssh -o BatchMode=yes -o ConnectTimeout=12 -p "$T_PORT" -i "$KEY" "$T_USER@$T_HOST" \
        WEB_CONTAINER_FILTER="$WEB_CONTAINER_FILTER" WEB_CHECK_PORT="$WEB_CHECK_PORT" 'bash -s' <<'REMOTE'
set -euo pipefail
CTR=$(docker ps -q --filter "name=$WEB_CONTAINER_FILTER" | head -1)
[ -n "$CTR" ] || { echo "FAIL: no running web container matching $WEB_CONTAINER_FILTER"; exit 1; }
docker restart "$CTR" >/dev/null
ok=""
code=""
# node type-strips the whole src/ tree on boot,
# which is slow on a small VPS — poll well past the first bind.
for _ in $(seq 1 45); do
    sleep 2
    # The web is healthy when it proxies /api to the gated backend (401). A 200
    # here means the admin-token gate is off and the control plane is exposed;
    # 000/5xx mean the web is not serving yet.
    code=$(curl -s -o /dev/null -w '%{http_code}' "localhost:$WEB_CHECK_PORT/api/nodeInfo" || true)
    if [ "$code" = 401 ]; then ok=1; break; fi
done
if [ -n "$ok" ]; then
    echo "OK: web serves and gates /api on :$WEB_CHECK_PORT"
else
    echo "FAIL: web does not serve a gated /api after restart (last code=$code)"
    docker logs --since 2m "$CTR" | tail -5
    exit 1
fi
REMOTE
}

patch_host() {
    ship_backend "$1"
    ship_web "$1"
}

main() {
    [ $# -ge 1 ] || { echo "usage: $0 <host|user@host:port|all> [...]"; exit 1; }
    build_backend
    build_web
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
    echo "==> all done (deployed from local build, no GHCR pull)"
}

main "$@"
