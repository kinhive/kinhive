#!/usr/bin/env bash
# Verify the deploy gate's `images` gate against the two reference shapes a host
# records (Story 514).
#
# A release deploy records `repo@sha256:<digest>` and the gate compares it with
# the running image's RepoDigests. A hot-patch records the image ID of a locally
# built image — which has no RepoDigests — so the gate must accept
# `sha256:<image id>` and compare it with the container's `.Image` directly.
#
#   bash scripts/tests/deploy-gate-image-reference.test.sh
set -euo pipefail

gate="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/deploy-gate.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

failures=0
pass() { printf 'ok   %s\n' "$1"; }
fail() {
    printf 'FAIL %s: %s\n' "$1" "$2"
    failures=$((failures + 1))
}

# ── Fake docker ──────────────────────────────────────────────────────────────
# Answers only the calls the images gate makes, from the fixture directory, so
# the gate's reference handling is testable without a daemon or an image.
mkdir -p "$work/bin" "$work/fixture" "$work/deploy"
cat >"$work/bin/docker" <<'FAKE'
#!/usr/bin/env bash
set -euo pipefail
fixture="${FAKE_DOCKER_FIXTURE:?}"
case "${1:-}" in
    compose)
        # docker compose -f <file> ps -q <service>
        shift
        service=""
        while [ $# -gt 0 ]; do
            case "$1" in
                -f | --file) shift 2 ;;
                ps | -q) shift ;;
                *) service="$1" ; shift ;;
            esac
        done
        cat "$fixture/cid-$service" 2>/dev/null || true
        ;;
    inspect)
        # docker inspect -f '{{.Image}}' <cid>
        cat "$fixture/image-${4:-}" 2>/dev/null || true
        ;;
    image)
        # docker image inspect -f '{{range .RepoDigests}}…' <image id>
        cat "$fixture/digests-${5:-}" 2>/dev/null || true
        ;;
    *) exit 1 ;;
esac
FAKE
chmod +x "$work/bin/docker"

compose_stub="$work/deploy/docker-compose.prod.yml"
printf 'services: {}\n' >"$compose_stub"

backend_id='sha256:1111111111111111111111111111111111111111111111111111111111111111'
web_id='sha256:2222222222222222222222222222222222222222222222222222222222222222'
printf 'cid-backend\n' >"$work/fixture/cid-backend"
printf 'cid-web\n' >"$work/fixture/cid-web"
printf '%s\n' "$backend_id" >"$work/fixture/image-cid-backend"
printf '%s\n' "$web_id" >"$work/fixture/image-cid-web"

run_gate() { # <case> <backend ref> <web ref> <expected result> <detail substring>
    local case_name="$1" backend_ref="$2" web_ref="$3" want="$4" needle="$5" out rc=0
    cat >"$work/deploy/.env" <<EOF
KINHIVE_BACKEND_IMAGE=$backend_ref
KINHIVE_WEB_IMAGE=$web_ref
EOF
    out=$(PATH="$work/bin:$PATH" FAKE_DOCKER_FIXTURE="$work/fixture" \
        "$gate" --dir "$work/deploy" --only images 2>&1) || rc=$?
    if [ "$want" = PASS ] && [ "$rc" -ne 0 ]; then
        fail "$case_name" "gate exited $rc: $out"
        return
    fi
    if [ "$want" = FAIL ] && [ "$rc" -eq 0 ]; then
        fail "$case_name" "gate passed, expected a failure: $out"
        return
    fi
    case "$out" in
        *"images"*"$want"*)
            ;;
        *)
            fail "$case_name" "no '$want' verdict for images: $out"
            return
            ;;
    esac
    if [ -n "$needle" ]; then
        case "$out" in
            *"$needle"*) ;;
            *)
                fail "$case_name" "detail does not carry '$needle': $out"
                return
                ;;
        esac
    fi
    pass "$case_name"
}

# 1. A hot-patched host records the image ID of a locally built image.
run_gate "recorded image id matches the container" \
    "$backend_id" "$web_id" PASS "runs the recorded image id"

# 2. The container was recreated from something else since the record was written.
run_gate "recorded image id differs from the container" \
    'sha256:3333333333333333333333333333333333333333333333333333333333333333' "$web_id" FAIL \
    "recorded is sha256:3333"

# 3. A release deploy still compares RepoDigests.
printf '%s\n' 'ghcr.io/kinhive/kinhive-backend@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' \
    >"$work/fixture/digests-$backend_id"
printf '%s\n' 'ghcr.io/kinhive/kinhive-web@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' \
    >"$work/fixture/digests-$web_id"
run_gate "recorded release digest matches the image" \
    'ghcr.io/kinhive/kinhive-backend@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' \
    'ghcr.io/kinhive/kinhive-web@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' \
    PASS "recorded in .env"

# 4. A moved digest is still a failure.
run_gate "recorded release digest differs from the image" \
    'ghcr.io/kinhive/kinhive-backend@sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc' \
    'ghcr.io/kinhive/kinhive-web@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' \
    FAIL "runs sha256:aaaa"

# 5. A tag is never a record.
run_gate "a tag is not a record" \
    "ghcr.io/kinhive/kinhive-backend:latest" "$web_id" FAIL "is not a digest"

if [ "$failures" -ne 0 ]; then
    printf '\ndeploy-gate image reference: FAIL (%d)\n' "$failures" >&2
    exit 1
fi
printf '\ndeploy-gate image reference: OK (5 cases)\n'
