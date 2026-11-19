#!/usr/bin/env bash
# Host side of scripts/hot-patch.sh: build one image per application service on
# top of the release this host records, write the new images into the
# deployment's .env and recreate the stack from them.
#
# Both production services run on a read-only root filesystem
# (specs/deployment-security.md § "Container Surface", CONTAINER-003), so a
# deploy cannot write a file into a running container. It replaces the image
# instead: `FROM <recorded release digest>` plus the artifacts the operator
# machine built, which keeps the entrypoint, the healthcheck and the base's
# library set from the release the host already ran.
#
# Inputs (environment, set by scripts/hot-patch.sh):
#   KINHIVE_HOTPATCH_STAGE   directory holding backend/{kinhive-backend,sql} and web/{src,public}
#   KINHIVE_BUILD_SHA        commit the staged artifacts were built from
#   KINHIVE_MIGRATIONS_DEST  absolute path the backend binary resolves SQL migrations from
#   KINHIVE_DEPLOY_DIR       deployment directory (default /opt/kinhive)
#
# The recorded base is the release digest from deploy-state.json, or a digest in
# .env when the record has none. A host that records no digest refuses the
# deploy: basing on `:latest` or on the previous hot-patch image would silently
# change what runs.
set -euo pipefail

DEPLOY_DIR="${KINHIVE_DEPLOY_DIR:-/opt/kinhive}"
STAGE="${KINHIVE_HOTPATCH_STAGE:-/tmp/kinhive-hotpatch}"
SHA="${KINHIVE_BUILD_SHA:?KINHIVE_BUILD_SHA is required}"
MIGRATIONS_DEST="${KINHIVE_MIGRATIONS_DEST:?KINHIVE_MIGRATIONS_DEST is required}"
COMPOSE_FILE="$DEPLOY_DIR/docker-compose.prod.yml"
ENV_FILE="$DEPLOY_DIR/.env"
STATE_FILE="$DEPLOY_DIR/deploy-state.json"
SHORT="${SHA:0:12}"

die() {
    echo "hot-patch: $*" >&2
    exit 1
}

[ -f "$COMPOSE_FILE" ] || die "$COMPOSE_FILE not found (wrong deployment directory?)"
[ -f "$ENV_FILE" ] || die "$ENV_FILE not found — deploy the host with scripts/release.sh first"
[ -x "$STAGE/backend/kinhive-backend" ] || die "no backend binary in $STAGE/backend"
[ -d "$STAGE/web/src" ] || die "no web sources in $STAGE/web"
case "$MIGRATIONS_DEST" in
    *[[:space:]]*) die "KINHIVE_MIGRATIONS_DEST must not contain whitespace ($MIGRATIONS_DEST)" ;;
esac
command -v docker >/dev/null 2>&1 || die "docker is not installed on this host"

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

compose() { (cd "$DEPLOY_DIR" && docker compose -f "$COMPOSE_FILE" "$@"); }

env_value() { # <name> — the value of KEY in the deployment .env, empty when absent
    sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*//p" "$ENV_FILE" | tail -n1 |
        sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'$/\1/" -e 's/[[:space:]]*$//'
}

state_value() { # <backend_image|web_image> — the release record's current value
    [ -f "$STATE_FILE" ] || return 0
    python3 - "$STATE_FILE" "$1" <<'PY'
import json
import sys

try:
    with open(sys.argv[1], encoding="utf-8") as handle:
        record = json.load(handle)
except (OSError, ValueError):
    sys.exit(0)
print((record.get("current") or {}).get(sys.argv[2]) or "")
PY
}

recorded_digest() { # <backend|web> — the release digest this host runs
    local service="$1" var field candidate absent=""
    case "$service" in
        backend) var=KINHIVE_BACKEND_IMAGE ; field=backend_image ;;
        web) var=KINHIVE_WEB_IMAGE ; field=web_image ;;
        *) return 1 ;;
    esac
    for candidate in "$(state_value "$field")" "$(env_value "$var")"; do
        [ -n "$candidate" ] || continue
        case "$candidate" in
            *@sha256:*)
                if docker image inspect "$candidate" >/dev/null 2>&1; then
                    printf '%s' "$candidate"
                    return 0
                fi
                absent="$candidate"
                ;;
        esac
    done
    die "$service: the host records no release digest that is present on this host${absent:+ (the record names $absent, which was not pulled)} — deploy a release with scripts/release.sh first"
}

build_backend_image() {
    local base ctx tag
    base=$(recorded_digest backend) || exit 1
    ctx="$WORK/backend"
    mkdir -p "$ctx"
    cp "$STAGE/backend/kinhive-backend" "$ctx/kinhive-backend"
    cp -r "$STAGE/backend/sql/migrations" "$ctx/migrations"
    # The binary resolves migrations through the CARGO_MANIFEST_DIR it was
    # compiled with, so the image has to carry them at that path (the release
    # image keeps its own copy under /app/packages/backend).
    {
        printf 'FROM %s\n' "$base"
        printf 'COPY kinhive-backend /usr/local/bin/kinhive-backend\n'
        printf 'COPY migrations %s\n' "$MIGRATIONS_DEST"
    } >"$ctx/Dockerfile"
    tag="kinhive-backend:hotpatch-$SHORT"
    echo "==> building $tag from ${base##*/}"
    docker build --quiet --tag "$tag" "$ctx" >/dev/null
    BACKEND_IMAGE=$(docker inspect -f '{{.Id}}' "$tag")
}

build_web_image() {
    local base ctx tag
    base=$(recorded_digest web) || exit 1
    ctx="$WORK/web"
    mkdir -p "$ctx"
    cp -r "$STAGE/web/src" "$STAGE/web/public" "$ctx/"
    {
        printf 'FROM %s\n' "$base"
        printf 'COPY src /app/packages/web/src\n'
        printf 'COPY public /app/packages/web/public\n'
    } >"$ctx/Dockerfile"
    tag="kinhive-web:hotpatch-$SHORT"
    echo "==> building $tag from ${base##*/}"
    docker build --quiet --tag "$tag" "$ctx" >/dev/null
    WEB_IMAGE=$(docker inspect -f '{{.Id}}' "$tag")
}

record_image() { # <var> <image id> — update the key in place, or append it
    local var="$1" value="$2"
    if grep -q "^[[:space:]]*$var[[:space:]]*=" "$ENV_FILE"; then
        sed -i "s|^[[:space:]]*$var[[:space:]]*=.*|$var=$value|" "$ENV_FILE"
    else
        printf '%s=%s\n' "$var" "$value" >>"$ENV_FILE"
    fi
}

wait_healthy() { # <service> — poll the compose healthcheck, dump logs on failure
    local service="$1" cid="" status="" i
    for i in $(seq 1 90); do
        cid=$(compose ps -q "$service" 2>/dev/null | head -n1) || cid=""
        if [ -n "$cid" ]; then
            status=$(docker inspect -f '{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' "$cid" 2>/dev/null) || status=""
            [ "$status" = healthy ] && {
                echo "OK: $service healthy"
                return 0
            }
        fi
        sleep 2
    done
    [ -n "$cid" ] && docker logs --tail 20 "$cid" >&2 2>&1
    die "$service did not become healthy within 180s (last status: ${status:-unknown})"
}

probe_api() {
    local port code="" cid i
    port=$(env_value WEB_PORT)
    port="${port:-3000}"
    for i in $(seq 1 5); do
        code=$(curl -s -o /dev/null -w '%{http_code}' "localhost:$port/api/nodeInfo" 2>/dev/null || true)
        case "$code" in
            2* | 3* | 4*) break ;;
        esac
        sleep 2
    done
    case "$code" in
        2* | 3* | 4*)
            echo "OK: /api/nodeInfo answers $code through the web port ($port)"
            return
            ;;
    esac
    # The port is published on the host's loopback, which a run from another
    # network namespace cannot reach (--local, or a container beside the host's
    # daemon). Ask the web container itself — the same route the deploy gate uses.
    cid=$(compose ps -q web 2>/dev/null | head -n1) || cid=""
    if [ -n "$cid" ]; then
        code=$(docker exec "$cid" "${KINHIVE_NODE_BIN:-/nodejs/bin/node}" -e '
fetch(`http://127.0.0.1:${process.env.WEB_PORT}/api/nodeInfo`)
    .then((res) => process.stdout.write(String(res.status)))
    .catch(() => process.stdout.write("0"));
' 2>/dev/null) || code="0"
    fi
    case "$code" in
        2* | 3* | 4*) echo "OK: /api/nodeInfo answers $code through the web container" ;;
        *) die "/api/nodeInfo does not answer (host port $port, last code=${code:-none})" ;;
    esac
}

prune_previous_tags() {
    local repo="$1" keep="$2" ref
    while read -r ref; do
        [ "$ref" = "$keep" ] && continue
        docker image rm "$ref" >/dev/null 2>&1 || true
    done < <(docker images --format '{{.Repository}}:{{.Tag}}' "$repo" 2>/dev/null | grep ':hotpatch-' || true)
}

build_backend_image
build_web_image

record_image KINHIVE_BACKEND_IMAGE "$BACKEND_IMAGE"
record_image KINHIVE_WEB_IMAGE "$WEB_IMAGE"
echo "==> recorded ${BACKEND_IMAGE:0:19}… / ${WEB_IMAGE:0:19}… in $ENV_FILE"

compose up -d --no-build backend web
wait_healthy backend
wait_healthy web
probe_api

if [ -x "$DEPLOY_DIR/deploy-gate.sh" ]; then
    echo "==> deploy gate"
    "$DEPLOY_DIR/deploy-gate.sh" --dir "$DEPLOY_DIR" || die "the deploy gate failed after the hot-patch"
else
    echo "WARN: no deploy-gate.sh in $DEPLOY_DIR — skipped the post-deploy gate"
fi

prune_previous_tags kinhive-backend "kinhive-backend:hotpatch-$SHORT"
prune_previous_tags kinhive-web "kinhive-web:hotpatch-$SHORT"

echo "OK: hot-patch deployed commit $SHA"
