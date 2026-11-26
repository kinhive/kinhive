#!/usr/bin/env bash
# Live deploy gate for a Kinhive host: reports what the running stack is and
# fails when it drifted from the deployment contract (docs/10-deployment.md
# § Deployment gate).
#
# Gates:
#   images          backend/web images match the reference the host recorded (its
#                   .env, or the release record when .env has none): a release
#                   digest, or the image ID a locally built hot-patch recorded
#   binary          the backend binary in the container equals the recorded image's
#   data            /data/iroh is the named data volume, with no anonymous volume
#   relay           the endpoint uses the production n0 relay, never the canary set
#   connectionpath  each known peer's transport path (advisory) and sync state;
#                   an idle peer reads `unknown`, a peer whose sync reports an
#                   error fails the gate
#
# Read-only: docker inspect/cp/logs/exec and the backend API (through the web
# container when the API has no host listener), never a restart or a recreate.
# Exit 0 when every gate passed, 1 when one failed.
#
# Usage:
#   deploy-gate.sh [--dir <deployment dir>] [--only <gate[,gate]>]
#   deploy-gate.sh --connectionpath-verdict < peers.json
#
# `--dir` defaults to the directory holding this script (the Ansible role
# installs it next to the compose file). `--only` is a diagnostic aid for
# measuring one gate at a time. `--connectionpath-verdict` prints the
# connectionpath verdict for a `GET /api/peers` document on stdin and exits
# under the same rule a live run applies, so the decision is testable without a
# host.
set -uo pipefail

DIR=""
ONLY=""
CONNECTIONPATH_VERDICT=""
while [ $# -gt 0 ]; do
    case "$1" in
        --dir)
            DIR="${2:?--dir needs a value}"
            shift 2
            ;;
        --only)
            ONLY="${2:?--only needs a value}"
            shift 2
            ;;
        --connectionpath-verdict)
            CONNECTIONPATH_VERDICT=1
            shift
            ;;
        -h | --help)
            sed -n '2,29p' "$0"
            exit 0
            ;;
        *)
            echo "deploy-gate: unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

DIR="${DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}"
COMPOSE_FILE="$DIR/docker-compose.prod.yml"
ENV_FILE="$DIR/.env"
STATE_FILE="$DIR/deploy-state.json"
# The backend binary moved to /usr/local/bin/kinhive-backend with the crate
# rename; containers and images published before it still carry the old path.
BIN_NAMES="/usr/local/bin/kinhive-backend /usr/local/bin/backend-rs"
DEFAULT_API_PORT=46815
# The node binary inside the web container. Naming a base path tied the gate to
# one image: distroless ships `/nodejs/bin/node`, node:26-slim ships
# `/usr/local/bin/node`, and the image actually published was the slim one, so
# the probe answered with an empty body (Story 557). PID 1 is the web server's
# own node on either base, so the probe runs `/proc/1/exe`; set
# KINHIVE_NODE_BIN when the container was started some other way.
NODE_BIN="${KINHIVE_NODE_BIN:-/proc/1/exe}"

GATES=0
FAILURES=0
LINES=()

record() { # record <gate> <PASS|FAIL|WARN|SKIP> <detail>
    local gate="$1" result="$2"
    shift 2
    GATES=$((GATES + 1))
    [ "$result" = FAIL ] && FAILURES=$((FAILURES + 1))
    LINES+=("$(printf '%-14s %-4s %s' "$gate" "$result" "$*")")
}

selected() {
    [ -z "$ONLY" ] && return 0
    case ",$ONLY," in
        *",$1,"*) return 0 ;;
    esac
    return 1
}

# connectionpath_verdict < peers.json — prints "<verdict>\t<detail>" for a
# `GET /api/peers` document.
#
# `connectionPath` is advisory: it is inferred from a live connection's selected
# path and otherwise from the peer's open addresses, so a peer that is idle at
# probe time reports `unknown` (specs/endpoint-runtime.md § Connection Path
# Reporting, CONNPATH-003). Failing a deploy on that value fails a healthy host,
# so the transport is judged by the peer's own sync verdict instead: a peer
# reporting `syncState=error` is one whose replicated content could not be
# fetched, which is a broken transport regardless of how the connection looks.
# A relay-only peer set stays a warning — a degraded path, not a broken one.
connectionpath_verdict() {
    python3 -c '
import json
import sys

try:
    peers = json.load(sys.stdin)
except ValueError:
    print("FAIL\tGET /api/peers did not return a JSON document")
    sys.exit(0)
if not isinstance(peers, list):
    print("FAIL\tGET /api/peers did not return a peer list")
    sys.exit(0)
if not peers:
    print("SKIP\tno peers joined yet")
    sys.exit(0)

paths = [peer.get("connectionPath") or "unknown" for peer in peers]
states = [peer.get("syncState") or "unknown" for peer in peers]
summary = "%d peer(s): %d direct, %d relay, %d unknown; syncState %s" % (
    len(peers),
    paths.count("direct"),
    paths.count("relay"),
    paths.count("unknown"),
    ", ".join("%s=%d" % (state, states.count(state)) for state in sorted(set(states))),
)

failed = [peer.get("peerId") or "?" for peer, state in zip(peers, states) if state == "error"]
if failed:
    print("FAIL\t%d of %d peer(s) report syncState=error (%s)" % (
        len(failed), len(peers), ", ".join(failed[:3])))
elif "unknown" in paths:
    print("WARN\t" + summary)
elif "direct" in paths:
    print("PASS\t" + summary)
else:
    print("WARN\t" + summary + " (relay-only)")
'
}

if [ -n "$CONNECTIONPATH_VERDICT" ]; then
    verdict=$(connectionpath_verdict)
    case "$verdict" in
        *$'	'*) ;;
        *)
            verdict="FAIL"$'	'"the verdict function produced no result"
            ;;
    esac
    printf '%s\n' "$verdict"
    [ "${verdict%%$'	'*}" = FAIL ] && exit 1
    exit 0
fi

compose() { (cd "$DIR" && docker compose -f "$COMPOSE_FILE" "$@"); }
container_of() { compose ps -q "$1" 2>/dev/null | head -n1; }
env_of() {
    docker inspect -f '{{range .Config.Env}}{{println .}}{{end}}' "$1" 2>/dev/null |
        sed -n "s/^$2=//p"
}
short() { printf '%s' "${1:0:12}"; }

if ! command -v docker >/dev/null 2>&1; then
    echo "deploy-gate: docker is not installed on this host" >&2
    exit 2
fi
if [ ! -f "$COMPOSE_FILE" ]; then
    echo "deploy-gate: $COMPOSE_FILE not found (wrong --dir?)" >&2
    exit 2
fi

BACKEND_CID=$(container_of backend)
WEB_CID=$(container_of web)

env_value() { # <name> — the value of KEY in the deployment .env, empty when absent
    [ -f "$ENV_FILE" ] || return 0
    sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*//p" "$ENV_FILE" | tail -n1 |
        sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'$/\1/" -e 's/[[:space:]]*$//'
}

record_value() { # <backend_image|web_image> — the release record's current value
    [ -f "$STATE_FILE" ] || return 0
    python3 - "$STATE_FILE" "$1" <<'PY'
import json
import sys

try:
    with open(sys.argv[1], encoding="utf-8") as handle:
        record = json.load(handle)
except (OSError, ValueError):
    sys.exit(0)
value = (record.get("current") or {}).get(sys.argv[2]) or ""
print(value)
PY
}

recorded_image() { # <service> — "<image>\t<source>", empty when the host records none
    local service="$1" var field value
    case "$service" in
        backend)
            var=KINHIVE_BACKEND_IMAGE
            field=backend_image
            ;;
        web)
            var=KINHIVE_WEB_IMAGE
            field=web_image
            ;;
        *) return 1 ;;
    esac
    value=$(env_value "$var")
    if [ -n "$value" ]; then
        printf '%s\t%s' "$value" ".env"
        return 0
    fi
    value=$(record_value "$field")
    [ -n "$value" ] || return 0
    printf '%s\t%s' "$value" "deploy-state.json"
}

check_pinned_image() { # <service> <cid>
    local service="$1" cid="$2" var line expected source repo digest image_id candidate measured=""
    case "$service" in
        backend) var=KINHIVE_BACKEND_IMAGE ;;
        web) var=KINHIVE_WEB_IMAGE ;;
    esac
    if [ -z "$cid" ]; then
        record images FAIL "$service: container is not running"
        return
    fi
    line=$(recorded_image "$service")
    expected="${line%%$'\t'*}"
    source="${line#*$'\t'}"
    if [ -z "$expected" ]; then
        record images FAIL "$service: the host records no image — $var is missing from $ENV_FILE and $STATE_FILE has no current release; deploy with scripts/release.sh (or record a manual stack with release-state.sh plan/pin)"
        return
    fi
    case "$expected" in
        sha256:*) ;;
        *@sha256:*) ;;
        *)
            record images FAIL "$service: the recorded image is not a digest ($expected)"
            return
            ;;
    esac
    repo="${expected%@*}"
    digest="${expected##*@}"
    image_id=$(docker inspect -f '{{.Image}}' "$cid" 2>/dev/null)
    # A locally built image carries no RepoDigests, so scripts/hot-patch.sh
    # records its image ID instead of a repo digest and the comparison is direct.
    case "$expected" in
        sha256:*)
            if [ "$image_id" = "$expected" ]; then
                record images PASS "$service runs the recorded image id $expected ($source)"
            else
                record images FAIL "$service runs ${image_id:-no image}, recorded is $expected ($source)"
            fi
            return
            ;;
    esac
    while IFS= read -r candidate; do
        case "$candidate" in
            "$repo"@*) measured="$candidate" ;;
        esac
    done <<<"$(docker image inspect -f '{{range .RepoDigests}}{{println .}}{{end}}' "$image_id" 2>/dev/null)"
    if [ -z "$measured" ]; then
        record images FAIL "$service: the running image has no digest for $repo (locally built image)"
    elif [ "${measured##*@}" = "$digest" ]; then
        record images PASS "$service $measured (recorded in $source)"
    else
        record images FAIL "$service runs ${measured##*@}, recorded is $digest ($repo, $source)"
    fi
}

gate_images() {
    check_pinned_image backend "$BACKEND_CID"
    check_pinned_image web "$WEB_CID"
}

file_present() { # <container or image> <path>
    docker cp "$1:$2" - 2>/dev/null | tar -t -f - 2>/dev/null | grep -q .
}

container_file_hash() { # <container or image> <path> — the file's sha256, empty when absent
    local source="$1" path="$2" listing
    listing=$(docker cp "$source:$path" - 2>/dev/null | tar -t -f - 2>/dev/null)
    [ -n "$listing" ] || return 0
    docker cp "$source:$path" - 2>/dev/null | tar -xO -f - 2>/dev/null | sha256sum | cut -d' ' -f1
}

bin_path() { # <container or image> — the first known binary path present
    local source="$1" candidate
    for candidate in $BIN_NAMES; do
        if file_present "$source" "$candidate"; then
            printf '%s' "$candidate"
            return 0
        fi
    done
    return 1
}

gate_binary() {
    local expected_line expected created running image running_path image_path
    if [ -z "$BACKEND_CID" ]; then
        record binary SKIP "backend container is not running"
        return
    fi
    expected_line=$(recorded_image backend)
    expected="${expected_line%%$'\t'*}"
    if ! running_path=$(bin_path "$BACKEND_CID"); then
        record binary WARN "no backend binary at $BIN_NAMES in the running container — it does not look like the deployment image"
        return
    fi
    running=$(container_file_hash "$BACKEND_CID" "$running_path")
    if [ -z "$running" ]; then
        record binary WARN "no $running_path in the running container — it does not look like the deployment image"
        return
    fi
    if [ -z "$expected" ]; then
        record binary WARN "the host records no backend image to compare against"
        return
    fi
    case "$expected" in
        sha256:* | *@sha256:*) ;;
        *)
            record binary WARN "the recorded backend image is not a digest ($expected)"
            return
            ;;
    esac
    created=$(docker create --pull=never "$expected" 2>/dev/null)
    if [ -z "$created" ]; then
        record binary WARN "recorded image $expected is not present on this host"
        return
    fi
    image_path=$(bin_path "$created") || image_path=""
    image=""
    [ -n "$image_path" ] && image=$(container_file_hash "$created" "$image_path")
    docker rm -f "$created" >/dev/null 2>&1
    if [ -n "$image" ] && [ "$running" = "$image" ]; then
        record binary PASS "${running_path##*/} matches the recorded image ($(short "$running"))"
    else
        record binary WARN "${running_path##*/} $(short "$running") differs from the recorded image $(short "$image") — hot-patched build, the image digest does not describe the running code"
    fi
}

gate_data() {
    local mounts verdict result detail missing="" name
    if [ -z "$BACKEND_CID" ]; then
        record data SKIP "backend container is not running"
        return
    fi
    mounts=$(docker inspect -f '{{json .Mounts}}' "$BACKEND_CID" 2>/dev/null)
    if [ -z "$mounts" ]; then
        record data FAIL "cannot read the backend container's mounts"
        return
    fi
    verdict=$(printf '%s' "$mounts" | python3 -c '
import json, re, sys

ANONYMOUS = re.compile(r"^[0-9a-f]{64}$")
mounts = json.load(sys.stdin)
iroh = [m for m in mounts if m.get("Destination") == "/data/iroh"]
anonymous = [m for m in mounts if ANONYMOUS.match(str(m.get("Name", "")))]
if not iroh:
    print("FAIL\tnothing is mounted at /data/iroh")
elif len(iroh) > 1:
    print("FAIL\t%d mounts at /data/iroh" % len(iroh))
elif iroh[0].get("Type") != "volume":
    print("FAIL\t/data/iroh is a %s mount (%s), expected the named data volume" % (iroh[0].get("Type"), iroh[0].get("Source")))
elif ANONYMOUS.match(str(iroh[0].get("Name", ""))):
    print("FAIL\tanonymous volume %s is mounted at /data/iroh instead of the named data volume" % iroh[0].get("Name"))
elif anonymous:
    print("FAIL\tanonymous volume %s is mounted at %s" % (anonymous[0].get("Name"), anonymous[0].get("Destination")))
else:
    print("PASS\t/data/iroh is the named volume %s" % iroh[0].get("Name"))
')
    result="${verdict%%$'\t'*}"
    detail="${verdict#*$'\t'}"
    if [ "$result" = PASS ]; then
        for name in secret.key tickets.sqlite3; do
            if [ -z "$(docker cp "$BACKEND_CID:/data/iroh/$name" - 2>/dev/null | tar -t -f - 2>/dev/null)" ]; then
                missing="$missing $name"
            fi
        done
        if [ -n "$missing" ]; then
            result=FAIL
            detail="/data/iroh on the named volume is missing:$missing"
        else
            detail="$detail; identity and event store present"
        fi
    fi
    record data "$result" "$detail"
}

api_probe() { # api_probe <path> — prints an HTTP 200 body, or nothing
    local port body
    [ -n "${TOKEN:-}" ] || return 0
    port="${API_PORT:-$DEFAULT_API_PORT}"
    body=$(curl -fsS -m 10 -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:$port/api/$1" 2>/dev/null) &&
        { printf '%s' "$body"; return 0; }
    # A bridge deployment publishes no backend TCP port, so there is no host
    # listener to curl; ask through the web container, which shares the compose
    # network (specs/deployment-security.md § "Network Perimeter").
    [ -n "${WEB_CID:-}" ] || return 0
    docker exec -e API_TOKEN="$TOKEN" -e API_PATH="$1" "$WEB_CID" "$NODE_BIN" -e '
const url = `http://${process.env.BACKEND_STATS_HOST}:${process.env.BACKEND_STATS_PORT}/api/${process.env.API_PATH}`;
fetch(url, { headers: { Authorization: `Bearer ${process.env.API_TOKEN}` } })
    .then(async (res) => {
        if (!res.ok) process.exit(1);
        process.stdout.write(await res.text());
    })
    .catch(() => process.exit(1));
' 2>/dev/null
}

load_api_access() {
    API_PORT=$(env_of "$BACKEND_CID" BACKEND_STATS_PORT)
    API_PORT="${API_PORT:-$DEFAULT_API_PORT}"
    TOKEN=$(env_of "$BACKEND_CID" BACKEND_ADMIN_TOKEN)
    if [ -z "$TOKEN" ]; then
        TOKEN=$(docker cp "$BACKEND_CID:/data/iroh/admin.token" - 2>/dev/null |
            tar -xO -f - 2>/dev/null | tr -d '\r\n')
    fi
}

gate_relay() {
    local body relay canary started
    if [ -z "$BACKEND_CID" ]; then
        record relay SKIP "backend container is not running"
        return
    fi
    if [ -z "$TOKEN" ]; then
        record relay FAIL "no admin token (BACKEND_ADMIN_TOKEN or /data/iroh/admin.token)"
        return
    fi
    body=$(api_probe nodeInfo)
    if [ -z "$body" ]; then
        record relay FAIL "backend API did not answer (host port $API_PORT or the web container's upstream)"
        return
    fi
    relay=$(printf '%s' "$body" |
        python3 -c 'import json,sys; print((json.load(sys.stdin).get("nodeAddr") or {}).get("relayUrl") or "")')
    case "$relay" in
        *.relay.n0.iroh.link*) ;;
        *)
            record relay FAIL "endpoint relay is '$relay', expected the production n0 relay set"
            return
            ;;
    esac
    started=$(docker inspect -f '{{.State.StartedAt}}' "$BACKEND_CID" 2>/dev/null)
    canary=$(docker logs --since "$started" "$BACKEND_CID" 2>&1 | grep -c 'iroh-canary')
    if [ "$canary" != 0 ]; then
        record relay FAIL "$canary iroh-canary log line(s) since the container started"
        return
    fi
    record relay PASS "$relay; no iroh-canary lines since start"
}

gate_connectionpath() {
    local body verdict
    if [ -z "$BACKEND_CID" ]; then
        record connectionpath SKIP "backend container is not running"
        return
    fi
    if [ -z "$TOKEN" ]; then
        record connectionpath SKIP "no admin token"
        return
    fi
    body=$(api_probe peers)
    if [ -z "$body" ]; then
        record connectionpath FAIL "GET /api/peers did not answer (host port $API_PORT or the web container's upstream)"
        return
    fi
    verdict=$(printf '%s' "$body" | connectionpath_verdict)
    record connectionpath "${verdict%%$'\t'*}" "${verdict#*$'\t'}"
}

selected images && gate_images
selected binary && gate_binary
selected data && gate_data
if selected relay || selected connectionpath; then
    load_api_access
    selected relay && gate_relay
    selected connectionpath && gate_connectionpath
fi

printf 'deploy gate — %s\n\n' "$DIR"
printf '%-14s %-4s %s\n' gate result detail
for line in "${LINES[@]}"; do
    printf '%s\n' "$line"
done

if [ "$FAILURES" -eq 0 ]; then
    printf '\ndeploy-gate: PASS (%d gates)\n' "$GATES"
    exit 0
fi
printf '\ndeploy-gate: FAIL (%d of %d gates failed)\n' "$FAILURES" "$GATES"
exit 1
