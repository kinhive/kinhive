#!/usr/bin/env bash
# Boot the PRODUCTION images and prove the pair actually serves.
#
# The compose-e2e rig runs the dev flavor (`target: runtime-dev`), so it cannot
# see a production-only regression: a file the minimal image does not carry, the
# entrypoint shape, the absolute node path a healthcheck or a probe names, or a
# `cap_drop`/`no-new-privileges` flag the app cannot run under. This script
# builds both `runtime` stages, starts them on an empty named volume with the
# real compose healthchecks, and probes the API through the web container.
# It also asserts the production-only runtime properties: both root filesystems
# are read-only, a `docker cp` into either container is refused, and `/tmp` is a
# writable tmpfs (specs/deployment-security.md § "Container Surface").
#
# Read-only against the repository: it writes no file, and the stack it starts is
# a throwaway compose project (`SMOKE_PROJECT`) torn down on any exit.
#
# Usage: smoke-prod-images.sh [--no-build] [--keep]
#   --no-build  reuse the images the previous run built (a boot-only re-check)
#   --keep      leave the stack, volume and images in place for inspection
#
# Environment:
#   SMOKE_PROJECT    compose project name (default kinhive-prod-smoke)
#   SMOKE_WEB_PORT   host port the web UI is published on (default 39111)
#   SMOKE_IROH_PORT  host UDP port for the Iroh QUIC plane (default 39112)
#   SMOKE_TIMEOUT    seconds to wait for the stack to go healthy (default 180)
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPOSE_FILE="$REPO_ROOT/docker-compose.prod.yml"

project="${SMOKE_PROJECT:-kinhive-prod-smoke}"
web_port="${SMOKE_WEB_PORT:-39111}"
iroh_port="${SMOKE_IROH_PORT:-39112}"
timeout_s="${SMOKE_TIMEOUT:-180}"
build=true
keep=false

while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) build=false ;;
        --keep) keep=true ;;
        -h | --help)
            sed -n '2,23p' "$0"
            exit 0
            ;;
        *)
            echo "smoke-prod-images: unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done

web_image="${project}-web:local"
backend_image="${project}-backend:local"

# A private subnet derived from the published port, so the run does not collide
# with a real deployment's default `kinhive-net` range on the same daemon.
net_octet=$(((web_port - 39000) % 200 + 20))
export KINHIVE_NET_V4_SUBNET="10.${net_octet}.0.0/24"
export KINHIVE_NET_V4_GATEWAY="10.${net_octet}.0.1"
export KINHIVE_NET_V6_SUBNET="fd4b:9c1e:6b2a:$(printf '%x' "$net_octet")::/64"
export KINHIVE_NET_V6_GATEWAY="fd4b:9c1e:6b2a:$(printf '%x' "$net_octet")::1"
export KINHIVE_BACKEND_IMAGE="$backend_image"
export KINHIVE_WEB_IMAGE="$web_image"
export WEB_PORT="$web_port"
export WEB_PUBLISH_HOST=127.0.0.1
export IROH_BIND_PORT="$iroh_port"

compose() {
    docker compose -p "$project" -f "$COMPOSE_FILE" "$@"
}

dump() {
    echo "--- docker compose ps ---" >&2
    compose ps >&2 2>&1 || true
    for service in backend web; do
        local cid
        cid=$(compose ps -q "$service" 2>/dev/null || true)
        [ -n "$cid" ] || continue
        echo "--- last log lines: $service ($cid) ---" >&2
        docker logs --tail 25 "$cid" >&2 2>&1 || true
    done
}

cleanup() {
    local status=$?
    if [ "$keep" = false ]; then
        compose down -v --remove-orphans > /dev/null 2>&1 || true
        # Keep the images when the run failed: they are what a re-run with
        # `--no-build` inspects, and rebuilding the Rust image is minutes.
        if [ "$status" -eq 0 ]; then
            docker image rm -f "$web_image" "$backend_image" > /dev/null 2>&1 || true
        fi
    fi
    if [ "$status" -ne 0 ]; then
        echo "smoke-prod-images: FAIL (exit $status); images kept: $backend_image $web_image" >&2
    fi
    return "$status"
}
trap cleanup EXIT

fail() {
    echo "smoke-prod-images: $*" >&2
    exit 1
}

if [ "$build" = true ]; then
    echo "==> building the production images"
    docker build -q --target runtime \
        -f "$REPO_ROOT/packages/backend/Dockerfile" \
        -t "$backend_image" "$REPO_ROOT" > /dev/null
    docker build -q --target runtime \
        -f "$REPO_ROOT/packages/web/Dockerfile" \
        --build-arg "NODE_VERSION=$(tr -d '[:space:]v' < "$REPO_ROOT/.nvmrc")" \
        -t "$web_image" "$REPO_ROOT" > /dev/null
else
    for image in "$backend_image" "$web_image"; do
        docker image inspect "$image" > /dev/null 2>&1 ||
            fail "no image $image; run without --no-build first"
    done
fi

# The production web image must carry no shell: this is the property the dev
# flavor exists to keep out of a test, and the one a base-image bump can undo.
if docker run --rm --entrypoint /bin/sh "$web_image" -c true > /dev/null 2>&1; then
    fail "$web_image has a shell at /bin/sh"
fi
docker run --rm --entrypoint /nodejs/bin/node "$web_image" \
    -e 'process.exit(process.version.startsWith("v") ? 0 : 1)' > /dev/null ||
    fail "$web_image does not run /nodejs/bin/node"

echo "==> starting the production pair on an empty volume"
# Docker creates a named volume root-owned, and the backend runs as a non-zero
# uid: hand the volume over the way the `kinhive` role does, or the container
# cannot write its identity and exits with EACCES before its first healthcheck.
# `up --no-start` creates the network, the volume and the containers without
# starting them, so the volume name comes from compose rather than a guess.
compose up --no-start > /dev/null
backend_uid="${KINHIVE_BACKEND_UID:-65532}"
volume_name=$(compose config --format json |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["volumes"]["backend-data"]["name"])')
docker run --rm --network none --log-driver none -u 0 \
    -v "${volume_name}:/data" alpine:3 chown -R "$backend_uid" /data > /dev/null

if ! compose up -d --wait --wait-timeout "$timeout_s" > /dev/null; then
    dump
    fail "the production pair did not become healthy within ${timeout_s}s"
fi

web_cid=$(compose ps -q web)
backend_cid=$(compose ps -q backend)
[ -n "$web_cid" ] || fail "no web container"
[ -n "$backend_cid" ] || fail "no backend container"

# AC4: the compose command is the script alone, because the image entrypoint is
# the node binary. A `["node", ...]` command would still boot the dev flavor and
# fail only here.
entrypoint=$(docker inspect -f '{{json .Config.Entrypoint}}' "$web_cid")
cmd=$(docker inspect -f '{{json .Config.Cmd}}' "$web_cid")
[ "$entrypoint" = '["/nodejs/bin/node"]' ] ||
    fail "web entrypoint is $entrypoint, expected [\"/nodejs/bin/node\"]"
[ "$cmd" = '["src/server.mts"]' ] ||
    fail "web command is $cmd, expected [\"src/server.mts\"]"

# The real healthchecks, as compose configured them (not a probe written here).
for pair in "web:$web_cid" "backend:$backend_cid"; do
    service="${pair%%:*}"
    cid="${pair#*:}"
    health=$(docker inspect -f '{{if .State.Health}}{{.State.Health.Status}}{{end}}' "$cid")
    [ "$health" = "healthy" ] || fail "$service health is '$health', expected healthy"
done

# Read-only root filesystems (specs/deployment-security.md § "Container Surface",
# CONTAINER-003): the pair has to boot and serve under the flag, and a write into
# a running container has to be refused — that write was the deploy path before
# the images carried the code.
for pair in "web:$web_cid" "backend:$backend_cid"; do
    service="${pair%%:*}"
    cid="${pair#*:}"
    readonly=$(docker inspect -f '{{.HostConfig.ReadonlyRootfs}}' "$cid")
    [ "$readonly" = "true" ] || fail "$service rootfs is not read-only (ReadonlyRootfs=$readonly)"
done

backend_tmpfs=$(docker inspect -f '{{json .HostConfig.Tmpfs}}' "$backend_cid")
printf '%s' "$backend_tmpfs" | python3 -c '
import json
import sys

sys.exit(0 if "/tmp" in (json.load(sys.stdin) or {}) else 1)
' || fail "the backend container has no /tmp tmpfs ($backend_tmpfs)"

probe_dir=$(mktemp -d)
printf 'x' >"$probe_dir/probe"
for pair in "web:$web_cid" "backend:$backend_cid"; do
    service="${pair%%:*}"
    cid="${pair#*:}"
    if docker cp "$probe_dir/probe" "$cid:/kinhive-readonly-probe" >/dev/null 2>&1; then
        fail "$service accepted a docker cp into its rootfs"
    fi
done
rm -rf "$probe_dir"

# /tmp is the only writable path in either container, and the backend keeps
# SQLite's temporary files there.
docker exec "$web_cid" /nodejs/bin/node -e '
const fs = require("node:fs");
fs.writeFileSync("/tmp/kinhive-smoke", "ok");
process.stdout.write(fs.readFileSync("/tmp/kinhive-smoke", "utf8"));
' | grep -q ok || fail "the web container cannot write to its /tmp tmpfs"

# The API gate answers 401 through the web container's own port — the path the
# browser takes. Probing from the web container is also the only route: the
# backend publishes no TCP port (specs/deployment-security.md § "Network Perimeter").
status=$(docker exec "$web_cid" /nodejs/bin/node -e '
fetch(`http://127.0.0.1:${process.env.WEB_PORT}/api/nodeInfo`)
    .then((res) => process.stdout.write(String(res.status)))
    .catch(() => process.stdout.write("0"));
')
[ "$status" = "401" ] || fail "/api/nodeInfo through the web port answered '$status', expected 401"

# The web server serves the built bundle, not just the API proxy: the vite output
# is a file the minimal image has to carry.
root_status=$(docker exec "$web_cid" /nodejs/bin/node -e '
fetch(`http://127.0.0.1:${process.env.WEB_PORT}/`)
    .then((res) => process.stdout.write(String(res.status)))
    .catch(() => process.stdout.write("0"));
')
[ "$root_status" = "200" ] || fail "/ answered '$root_status' through the web port, expected 200"

echo "smoke-prod-images: OK (web healthy, backend healthy, /api/nodeInfo 401, / 200)"
