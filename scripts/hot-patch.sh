#!/usr/bin/env bash
# Hot-patch a running Kinhive backend container with a locally built binary.
#
# Build locally (seconds with a warm cache), copy the binary into the running
# container and restart it: a ~2 minute development loop instead of a full CI
# image build. CI images stay the source of truth — re-run the Ansible playbook
# after merging to restore the image build.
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
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INVENTORY="${MIKRUS_INVENTORY:-<private-inventory>}"
KEY="${MIKRUS_KEY:-<deploy-key>}"
CONTAINER_FILTER="${HOTPATCH_CONTAINER:-kinhive-backend}"
API_CHECK_PORT="${HOTPATCH_API_PORT:-46815}"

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

build() {
    local target_flag="" bin
    if [ "$TARGET" = gnu ]; then
        bin="$REPO_ROOT/target/release/backend-rs"
    else
        target_flag="--target $TARGET"
        bin="$REPO_ROOT/target/$TARGET/release/backend-rs"
        export CC_x86_64_unknown_linux_musl="${CC_x86_64_unknown_linux_musl:-$MUSL_CC}"
        export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="${CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER:-$MUSL_CC}"
    fi
    echo "==> building backend-rs (release, ${TARGET})"
    # shellcheck disable=SC2086
    nice -n 19 ionice -c 3 cargo build --release $target_flag \
        --manifest-path "$REPO_ROOT/packages/backend/Cargo.toml" 2>&1 | tail -2
    BIN="$bin"
    [ -x "$BIN" ] || { echo "build failed: no $BIN"; exit 1; }
    if [ "$TARGET" != gnu ] && ! ldd "$BIN" 2>&1 | grep -qE 'not a dynamic executable|statically linked'; then
        echo "FAIL: $BIN is dynamic — the musl toolchain did not produce a static binary"; exit 1
    fi
}

patch_host() {
    local target="$1" user host port
    user="${target%@*}"
    host="${target#*@}"; host="${host%%:*}"
    port="${target##*:}"
    echo "==> hot-patching $target"
    scp -q -o BatchMode=yes -o ConnectTimeout=12 -P "$port" -i "$KEY" \
        "$BIN" "$user@$host:/tmp/backend-rs.hotpatch"
    # The binary resolves SQL migrations via its build-time CARGO_MANIFEST_DIR
    # path, so ship them under that exact path. `docker cp -` extracts a tar
    # stream and creates missing parent directories.
    local stage
    stage="$(mktemp -d)"
    mkdir -p "$stage$REPO_ROOT/packages/backend/src/sql"
    cp -r "$REPO_ROOT/packages/backend/src/sql/migrations" "$stage$REPO_ROOT/packages/backend/src/sql/"
    tar -C "$stage" -cf - "${REPO_ROOT#/}/packages/backend/src/sql/migrations" \
        | ssh -o BatchMode=yes -o ConnectTimeout=12 -p "$port" -i "$KEY" "$user@$host" \
            "docker cp - \$(docker ps -q --filter name=$CONTAINER_FILTER | head -1):/"
    rm -rf "$stage"
    ssh -o BatchMode=yes -o ConnectTimeout=12 -p "$port" -i "$KEY" "$user@$host" \
        CONTAINER_FILTER="$CONTAINER_FILTER" API_CHECK_PORT="$API_CHECK_PORT" 'bash -s' <<'REMOTE'
set -euo pipefail
CTR=$(docker ps -q --filter "name=$CONTAINER_FILTER" | head -1)
[ -n "$CTR" ] || { echo "FAIL: no running container matching $CONTAINER_FILTER"; exit 1; }
docker cp /tmp/backend-rs.hotpatch "$CTR":/usr/local/bin/backend-rs
rm -f /tmp/backend-rs.hotpatch
docker restart "$CTR" >/dev/null
ok=""
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 2
    # The API is up if it answers at all on the route — 200 (no gate) or 401
    # (admin-token gate on) are both healthy; 400/404 mean the route is live.
    # Only connection refusal (000) or a 5xx means the node is not serving.
    code=$(curl -s -o /dev/null -w '%{http_code}' "localhost:$API_CHECK_PORT/api/nodeInfo" || true)
    case "$code" in
        2*|3*|4*) ok=1; break ;;
    esac
done
if [ -n "$ok" ]; then
    echo "OK: patched container responds on :$API_CHECK_PORT"
else
    echo "FAIL: nodeInfo does not respond after restart"
    docker logs --since 2m "$CTR" | tail -5
    exit 1
fi
REMOTE
}

main() {
    [ $# -ge 1 ] || { echo "usage: $0 <host|user@host:port|all> [...]"; exit 1; }
    build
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
    echo "==> all done (CI images remain the source of truth)"
}

main "$@"
