#!/usr/bin/env bash
# Verify hot-patch-remote.sh against a stubbed docker that records argv (Story 566).
#
# The host side used to assume the read-only production pair: one compose file
# name, a bare `docker`, and a digest-only build base. The knobs this story adds
# — KINHIVE_COMPOSE_FILE, KINHIVE_DOCKER, KINHIVE_ALLOW_TAG_BASE — are exercised
# end to end here, plus the unchanged digest path, with the stub recording every
# docker argv and stashing each generated Dockerfile so the FROM line is visible
# after the script cleaned its workdir.
#
#   bash scripts/tests/hot-patch-remote.test.sh
#   REMOTE_SCRIPT=/path/to/old-hot-patch-remote.sh bash scripts/tests/hot-patch-remote.test.sh
#       (red run against a pre-change copy of the script)
set -euo pipefail

remote="${REMOTE_SCRIPT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/hot-patch-remote.sh}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

failures=0
pass() { printf 'ok   %s\n' "$1"; }
fail() {
    printf 'FAIL %s: %s\n' "$1" "$2"
    failures=$((failures + 1))
}

# ── Stubs ────────────────────────────────────────────────────────────────────
# `docker` records its argv on $ARGV_LOG, then answers what the script asks:
# `image inspect <ref>` succeeds only for refs listed in $PRESENT_IMAGES (that
# is how "present on this host" is faked), `inspect -f` answers the healthcheck
# and the built tag's image ID, `build` stashes the context's Dockerfile under
# $KEPT_DOCKERFILES/<tag>. `compose ps -q` hands back a container id, everything
# else succeeds silently.
mkdir -p "$work/bin" "$work/packaged" "$work/kept"
cat >"$work/bin/docker" <<'STUB'
#!/usr/bin/env bash
{
    printf '%s' "$(basename "$0")"
    printf ' %q' "$@"
    printf '\n'
} >>"$ARGV_LOG"
case "${1:-}" in
    image)
        case "${2:-}" in
            inspect) grep -qFx -- "$3" "$PRESENT_IMAGES" ;;
        esac
        ;;
    inspect)
        case "$3" in
            *Health*) echo healthy ;;
            *Id*) printf 'sha256:%064x\n' 42 ;;
        esac
        ;;
    build)
        shift
        tag="" ctx=""
        while [ $# -gt 0 ]; do
            case "$1" in
                --tag) tag="$2" ; shift 2 ;;
                --quiet) shift ;;
                *) ctx="$1" ; shift ;;
            esac
        done
        cp "$ctx/Dockerfile" "$KEPT_DOCKERFILES/$tag.Dockerfile"
        ;;
    compose)
        shift
        while [ $# -gt 0 ]; do
            case "$1" in
                -f) shift 2 ;;
                ps)
                    shift
                    if [ "${1:-}" = -q ]; then
                        shift
                        if [ -n "${1:-}" ]; then echo "cid-$1"; fi
                    fi
                    ;;
                *) shift ;;
            esac
        done
        ;;
    exec) echo 200 ;;
esac
# Unmatched calls (`images`, `logs`, `image rm`, …) succeed silently; the exit
# status of the last command run is the stub's answer.
STUB
chmod +x "$work/bin/docker"
cp "$work/bin/docker" "$work/packaged/docker"

# `sudo -n` records its argv — the KINHIVE_DOCKER prefix — then execs the
# command, so the packaged docker stub runs at its absolute path.
cat >"$work/bin/sudo" <<'STUB'
#!/usr/bin/env bash
{
    printf 'sudo'
    printf ' %q' "$@"
    printf '\n'
} >>"$ARGV_LOG"
[ "${1:-}" = "-n" ] && shift
exec "$@"
STUB
chmod +x "$work/bin/sudo"

# The /api/nodeInfo probe through the host port answers immediately.
cat >"$work/bin/curl" <<'STUB'
#!/usr/bin/env bash
echo 200
STUB
chmod +x "$work/bin/curl"

# ── Fixtures ─────────────────────────────────────────────────────────────────
build_sha="0123456789abcdef0123456789abcdef01234567"
short="${build_sha:0:12}"
mkdir -p "$work/stage/backend/sql/migrations" "$work/stage/web/src" "$work/stage/web/public"
printf '#!/bin/sh\n' >"$work/stage/backend/kinhive-backend"
chmod +x "$work/stage/backend/kinhive-backend"
touch "$work/stage/backend/sql/migrations/0001.sql" "$work/stage/web/src/.keep" "$work/stage/web/public/.keep"

reset_case() {
    rm -rf "$work/deploy"
    mkdir -p "$work/deploy" "$work/kept"
    : >"$work/argv.log"
    : >"$work/present-images"
    printf 'services: {}\n' >"$work/deploy/docker-compose.prod.yml"
}

pin_images() { # <backend ref> <web ref> — the image pins .env carries
    cat >"$work/deploy/.env" <<EOF
WEB_PORT=3000
KINHIVE_BACKEND_IMAGE=$1
KINHIVE_WEB_IMAGE=$2
EOF
}

present() { printf '%s\n' "$@" >"$work/present-images"; }

out="" rc=0
run_remote() { # <env assignment>... — the host side against $work/deploy
    env "$@" \
        PATH="$work/bin:$PATH" \
        ARGV_LOG="$work/argv.log" \
        PRESENT_IMAGES="$work/present-images" \
        KEPT_DOCKERFILES="$work/kept" \
        KINHIVE_HOTPATCH_STAGE="$work/stage" \
        KINHIVE_BUILD_SHA="$build_sha" \
        KINHIVE_MIGRATIONS_DEST="$work/migrations-dest" \
        KINHIVE_DEPLOY_DIR="$work/deploy" \
        bash "$remote" 2>&1
}

check() { # <case> <PASS|FAIL> <needle> — verdict on the last run_remote
    local name="$1" want="$2" needle="$3"
    if [ "$want" = PASS ] && [ "$rc" -ne 0 ]; then
        fail "$name" "remote exited $rc: $out"
        return
    fi
    if [ "$want" = FAIL ] && [ "$rc" -eq 0 ]; then
        fail "$name" "remote exited 0, expected a refusal: $out"
        return
    fi
    case "$out" in
        *"$needle"*) pass "$name" ;;
        *) fail "$name" "output does not carry '$needle': $out" ;;
    esac
}

assert_out() { # <case> <needle> — extra assertion on the last run's output
    case "$out" in
        *"$2"*) pass "$1" ;;
        *) fail "$1" "output does not carry '$2': $out" ;;
    esac
}

assert_built_from() { # <built tag prefix> <expected FROM ref>
    local dockerfile="$work/kept/$1:hotpatch-$short.Dockerfile"
    if [ -f "$dockerfile" ] && grep -qx "FROM $2" "$dockerfile"; then
        pass "the $1 image is built FROM $2"
    else
        fail "the $1 image is built FROM $2" \
            "kept Dockerfiles: $(ls "$work/kept" 2>/dev/null | tr '\n' ' ')— $(cat "$dockerfile" 2>/dev/null)"
    fi
}

assert_log() { # <case> <needle> — the recorded docker argv carries the needle
    if grep -qF -- "$2" "$work/argv.log"; then
        pass "$1"
    else
        fail "$1" "docker argv: $(cat "$work/argv.log")"
    fi
}

# 1. Default: no digest record anywhere and no opt-in — the refusal names the
#    record file it read.
reset_case
printf 'WEB_PORT=3000\n' >"$work/deploy/.env"
rc=0 ; out=$(run_remote) || rc=$?
check "no record and no opt-in still refuses" FAIL "deploy-state.json"

# 2. Opt-in + a pinned non-:latest tag present locally builds FROM that tag and
#    prints the chosen base.
reset_case
pin_images "kinhive-backend:pin-1" "kinhive-web:pin-1"
present "kinhive-backend:pin-1" "kinhive-web:pin-1"
rc=0 ; out=$(run_remote KINHIVE_ALLOW_TAG_BASE=1) || rc=$?
check "opt-in accepts a pinned tag present locally" PASS "OK: hot-patch deployed"
assert_built_from "kinhive-backend" "kinhive-backend:pin-1"
assert_built_from "kinhive-web" "kinhive-web:pin-1"
assert_out "the chosen base is printed" "from kinhive-backend:pin-1"

# 3. Opt-in + :latest is still a refusal — a moving tag changes what runs under
#    an unchanged record.
reset_case
pin_images "kinhive-backend:latest" "kinhive-web:latest"
present "kinhive-backend:latest" "kinhive-web:latest"
rc=0 ; out=$(run_remote KINHIVE_ALLOW_TAG_BASE=1) || rc=$?
check "opt-in refuses a :latest pin" FAIL "deploy-state.json"
assert_out "the refusal names the rejected tag" "non-:latest"

# 4. KINHIVE_COMPOSE_FILE is what compose is invoked with.
reset_case
rm "$work/deploy/docker-compose.prod.yml"
printf 'services: {}\n' >"$work/deploy/stack.yml"
pin_images "kinhive-backend:pin-1" "kinhive-web:pin-1"
present "kinhive-backend:pin-1" "kinhive-web:pin-1"
rc=0 ; out=$(run_remote KINHIVE_ALLOW_TAG_BASE=1 KINHIVE_COMPOSE_FILE=stack.yml) || rc=$?
check "compose-file override deploys" PASS "OK: hot-patch deployed"
assert_log "compose ran with the override file" "compose -f $work/deploy/stack.yml"

# 5. KINHIVE_DOCKER="sudo -n <absolute path>" executes through the prefix.
reset_case
pin_images "kinhive-backend:pin-1" "kinhive-web:pin-1"
present "kinhive-backend:pin-1" "kinhive-web:pin-1"
rc=0 ; out=$(run_remote KINHIVE_ALLOW_TAG_BASE=1 KINHIVE_DOCKER="sudo -n $work/packaged/docker") || rc=$?
check "docker-command prefix deploys" PASS "OK: hot-patch deployed"
assert_log "docker executed through sudo -n and the absolute path" \
    "sudo -n $work/packaged/docker compose -f $work/deploy/docker-compose.prod.yml"
assert_log "image inspect executed through the prefix" \
    "sudo -n $work/packaged/docker image inspect"

# 6. The digest path is unchanged: a digest in deploy-state.json stays the base
#    without the opt-in, ahead of an .env pin.
reset_case
backend_digest="ghcr.io/kinhive/kinhive-backend@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
web_digest="ghcr.io/kinhive/kinhive-web@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
cat >"$work/deploy/deploy-state.json" <<JSON
{"current": {"backend_image": "$backend_digest", "web_image": "$web_digest"}}
JSON
pin_images "kinhive-backend:pin-1" "kinhive-web:pin-1"
present "$backend_digest" "$web_digest" "kinhive-backend:pin-1" "kinhive-web:pin-1"
rc=0 ; out=$(run_remote) || rc=$?
check "a recorded digest deploys without the opt-in" PASS "OK: hot-patch deployed"
assert_built_from "kinhive-backend" "$backend_digest"
assert_built_from "kinhive-web" "$web_digest"

if [ "$failures" -ne 0 ]; then
    printf '\nhot-patch-remote: FAIL (%d)\n' "$failures" >&2
    exit 1
fi
printf '\nhot-patch-remote: OK (6 cases)\n'
