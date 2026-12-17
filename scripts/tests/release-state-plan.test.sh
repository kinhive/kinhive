#!/usr/bin/env bash
# Verify the deployment time `release-state.sh plan` records.
#
# A skip plan is also the repair path: a deploy that recreated the stack and
# then failed its gate never reached `Record the release`, so the host runs the
# new build while `deploy-state.json` still names the one before it. Repairing
# that host with a normal deploy takes the skip branch — and the record it
# returns describes the build that runs, so its timestamp must too. Inheriting
# the stale record's `deployed_at` dates a build that never ran on that date.
# The retag case is the opposite rule: the same digests did not redeploy, so
# the recorded time stands.
#
#   bash scripts/tests/release-state-plan.test.sh
set -euo pipefail

state_script="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/release-state.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

failures=0
pass() { printf 'ok   %s\n' "$1"; }
fail() {
    printf 'FAIL %s: %s\n' "$1" "$2"
    failures=$((failures + 1))
}

backend_repo=ghcr.io/kinhive/kinhive-backend
web_repo=ghcr.io/kinhive/kinhive-web
now=2031-02-03T04:05:06Z
mkdir -p "$work/bin" "$work/fixture" "$work/deploy"

# ── Fake docker ──────────────────────────────────────────────────────────────
# Answers only the calls `plan` makes — resolve the tag, read what the two
# containers run — from the fixture directory, so the record logic is testable
# without a daemon or an image. The fixture names are the references with every
# character outside `[A-Za-z0-9._-]` replaced; the harness below writes them by
# the same rule.
key() { printf '%s' "${1//[^A-Za-z0-9._-]/_}"; }

cat >"$work/bin/docker" <<'FAKE'
#!/usr/bin/env bash
set -euo pipefail
fixture="${FAKE_DOCKER_FIXTURE:?}"
key() { printf '%s' "${1//[^A-Za-z0-9._-]/_}"; }
case "${1:-}" in
    pull)
        exit 0
        ;;
    compose)
        # docker compose -f <file> ps -q <service>
        shift
        service=""
        while [ $# -gt 0 ]; do
            case "$1" in
                -f | --file) shift 2 ;;
                ps | -q) shift ;;
                *)
                    service="$1"
                    shift
                    ;;
            esac
        done
        cat "$fixture/cid-$service" 2>/dev/null || true
        ;;
    inspect)
        # docker inspect -f '{{.Image}}' <container id>
        cat "$fixture/image-${4:-}" 2>/dev/null || true
        ;;
    image)
        # docker image inspect -f '{{range .RepoDigests}}…' <reference>
        cat "$fixture/digests-$(key "${5:-}")" 2>/dev/null || true
        ;;
    *) exit 1 ;;
esac
FAKE
chmod +x "$work/bin/docker"

# ── Frozen clock ─────────────────────────────────────────────────────────────
# The plan reads its own `now` from `date -u`; freezing that one call makes the
# recorded timestamp assertable instead of a moving target.
real_date=$(command -v date)
cat >"$work/bin/date" <<FAKE
#!/usr/bin/env bash
if [ "\${1:-}" = -u ] && [ "\${2:-}" = +%Y-%m-%dT%H:%M:%SZ ]; then
    printf '%s\\n' "\$FAKE_NOW"
    exit 0
fi
exec "$real_date" "\$@"
FAKE
chmod +x "$work/bin/date"

# ── Fixtures ─────────────────────────────────────────────────────────────────
# digest <repo> <seed> — a distinct `repo@sha256:…` reference per seed; the
# record holds that form, because the plan reads what a container runs as a
# RepoDigests entry.
digest() {
    python3 -c 'import hashlib, sys; print(sys.argv[1] + "@sha256:" + hashlib.sha256(sys.argv[2].encode()).hexdigest())' "$1" "$2"
}

# released <tag> <backend ref> <web ref> — what pulling <tag> resolves to.
released() {
    local tag="$1"
    printf '%s\n' "$2" >"$work/fixture/digests-$(key "$backend_repo:$tag")"
    printf '%s\n' "$3" >"$work/fixture/digests-$(key "$web_repo:$tag")"
}

# running <backend ref> <web ref> — what the stack's two containers are. The
# container's image id is the digest of its own reference, and that image
# carries the reference in its RepoDigests, which is how the plan reads it.
running() {
    local backend="$1" web="$2" id
    printf '%s\n' cid-backend >"$work/fixture/cid-backend"
    printf '%s\n' cid-web >"$work/fixture/cid-web"
    id="${backend#*@}"
    printf '%s\n' "$id" >"$work/fixture/image-cid-backend"
    printf '%s\n' "$backend" >"$work/fixture/digests-$(key "$id")"
    id="${web#*@}"
    printf '%s\n' "$id" >"$work/fixture/image-cid-web"
    printf '%s\n' "$web" >"$work/fixture/digests-$(key "$id")"
}

# plan_into <state file> <output file> — run the plan against the fixtures.
plan_into() {
    PATH="$work/bin:$PATH" FAKE_DOCKER_FIXTURE="$work/fixture" FAKE_NOW="$now" \
        bash "$state_script" plan --dir "$work/deploy" --state "$1" \
            --tag latest --backend-repo "$backend_repo" --web-repo "$web_repo" >"$2"
}

# verify <case> — the python program on stdin asserts against PLAN, ORIGINAL
# and NOW; a non-zero exit prints its own message as the case's detail.
verify() {
    local case_name="$1" detail
    if detail=$(PLAN="$plan" ORIGINAL="$original" NOW="$now" python3 - 2>&1); then
        pass "$case_name"
    else
        fail "$case_name" "$detail"
    fi
}

incoming_backend=$(digest "$backend_repo" incoming-backend)
incoming_web=$(digest "$web_repo" incoming-web)
stale_backend=$(digest "$backend_repo" stale-backend)
stale_web=$(digest "$web_repo" stale-web)
outgoing_backend=$(digest "$backend_repo" outgoing-backend)
outgoing_web=$(digest "$web_repo" outgoing-web)
older_backend=$(digest "$backend_repo" older-backend)
older_web=$(digest "$web_repo" older-web)

# ── 1. The record names the incoming release under the same tag ──────────────
# Deploying the same release twice changes nothing, the record included.
released latest "$incoming_backend" "$incoming_web"
running "$incoming_backend" "$incoming_web"
original="$work/same-release.json"
cat >"$original" <<JSON
{
  "version": 1,
  "current": {
    "tag": "latest",
    "backend_image": "$incoming_backend",
    "web_image": "$incoming_web",
    "deployed_at": "2026-11-13T18:15:25Z"
  },
  "previous": {
    "tag": "sha-9f8e7d6",
    "backend_image": "$outgoing_backend",
    "web_image": "$outgoing_web",
    "deployed_at": "2026-11-02T09:41:55Z"
  },
  "updated_at": "2026-11-13T18:15:25Z"
}
JSON
plan="$work/plan-same-release.json"
plan_into "$original" "$plan"
verify "a record naming the incoming release is rewritten unchanged" <<'PY'
import json
import os
import sys

plan = json.load(open(os.environ["PLAN"]))
original = json.load(open(os.environ["ORIGINAL"]))
if plan["action"] != "skip":
    sys.exit("expected action skip, got %r" % plan["action"])
if plan["state"] != original:
    sys.exit("the record changed: %s" % json.dumps(plan["state"], sort_keys=True))
PY

# ── 2. Same digests under a new tag ──────────────────────────────────────────
# A retag of what already runs redeployed nothing: the recorded time stands and
# only the tag moves.
released latest "$incoming_backend" "$incoming_web"
running "$incoming_backend" "$incoming_web"
original="$work/retag.json"
cat >"$original" <<JSON
{
  "version": 1,
  "current": {
    "tag": "sha-1a2b3c4",
    "backend_image": "$incoming_backend",
    "web_image": "$incoming_web",
    "deployed_at": "2026-11-13T18:15:25Z"
  },
  "previous": {
    "tag": "sha-9f8e7d6",
    "backend_image": "$outgoing_backend",
    "web_image": "$outgoing_web",
    "deployed_at": "2026-11-02T09:41:55Z"
  },
  "updated_at": "2026-11-13T18:15:25Z"
}
JSON
plan="$work/plan-retag.json"
plan_into "$original" "$plan"
verify "a retag of the running digests keeps the recorded deployment time" <<'PY'
import json
import os
import sys

plan = json.load(open(os.environ["PLAN"]))
original = json.load(open(os.environ["ORIGINAL"]))
state = plan["state"]
if plan["action"] != "skip":
    sys.exit("expected action skip, got %r" % plan["action"])
if state["current"]["tag"] != "latest":
    sys.exit("current.tag is %r, expected latest" % state["current"]["tag"])
if state["current"]["deployed_at"] != original["current"]["deployed_at"]:
    sys.exit(
        "current.deployed_at moved from %r to %r; a retag redeployed nothing"
        % (original["current"]["deployed_at"], state["current"]["deployed_at"])
    )
PY

# ── 3. The record names the release from before an unrecorded deploy ─────────
# What `release.sh deploy` leaves behind when it fails after the recreate: the
# host runs the incoming build, the file still describes the outgoing one. The
# repair records the build that runs, so it must not inherit that release's
# date — and it must not rewrite `previous`, the field a rollback replays.
released latest "$incoming_backend" "$incoming_web"
running "$incoming_backend" "$incoming_web"
original="$work/stale-record.json"
cat >"$original" <<JSON
{
  "version": 1,
  "current": {
    "tag": "latest",
    "backend_image": "$stale_backend",
    "web_image": "$stale_web",
    "deployed_at": "2026-11-13T18:15:25Z"
  },
  "previous": {
    "tag": "sha-9f8e7d6",
    "backend_image": "$outgoing_backend",
    "web_image": "$outgoing_web",
    "deployed_at": "2026-11-02T09:41:55Z"
  },
  "updated_at": "2026-11-13T18:15:25Z"
}
JSON
plan="$work/plan-stale-record.json"
plan_into "$original" "$plan"
verify "a repair stamps now instead of the stale record's date" <<'PY'
import json
import os
import sys

plan = json.load(open(os.environ["PLAN"]))
original = json.load(open(os.environ["ORIGINAL"]))
now = os.environ["NOW"]
state = plan["state"]
if plan["action"] != "skip":
    sys.exit("expected action skip, got %r" % plan["action"])
if state["current"]["deployed_at"] != now:
    sys.exit(
        "current.deployed_at is %r, expected the plan's now (%r)"
        % (state["current"]["deployed_at"], now)
    )
if state["current"]["backend_image"] != plan["incoming"]["backend_image"]:
    sys.exit("current does not name the incoming backend image")
if state["current"]["tag"] != "latest":
    sys.exit("current.tag is %r, expected latest" % state["current"]["tag"])
if state["previous"] != original["previous"]:
    sys.exit("previous changed: %s" % json.dumps(state["previous"], sort_keys=True))
if state["updated_at"] != now:
    sys.exit("updated_at is %r, expected %r" % (state["updated_at"], now))
PY

# ── 4. A release that really moved ───────────────────────────────────────────
# The normal deploy path: the incoming release is stamped now and the outgoing
# one becomes `previous`, the pair a rollback replays.
released latest "$incoming_backend" "$incoming_web"
running "$outgoing_backend" "$outgoing_web"
original="$work/moved-release.json"
cat >"$original" <<JSON
{
  "version": 1,
  "current": {
    "tag": "latest",
    "backend_image": "$outgoing_backend",
    "web_image": "$outgoing_web",
    "deployed_at": "2026-12-01T10:00:00Z"
  },
  "previous": {
    "tag": "sha-9f8e7d6",
    "backend_image": "$older_backend",
    "web_image": "$older_web",
    "deployed_at": "2026-11-02T09:41:55Z"
  },
  "updated_at": "2026-12-01T10:00:00Z"
}
JSON
plan="$work/plan-moved-release.json"
plan_into "$original" "$plan"
verify "a moved release stamps now and records the outgoing one as previous" <<'PY'
import json
import os
import sys

plan = json.load(open(os.environ["PLAN"]))
original = json.load(open(os.environ["ORIGINAL"]))
now = os.environ["NOW"]
state = plan["state"]
if plan["action"] != "deploy":
    sys.exit("expected action deploy, got %r" % plan["action"])
if state["current"]["deployed_at"] != now:
    sys.exit(
        "current.deployed_at is %r, expected the plan's now (%r)"
        % (state["current"]["deployed_at"], now)
    )
if state["current"]["backend_image"] != plan["incoming"]["backend_image"]:
    sys.exit("current does not name the incoming backend image")
if state["previous"] != original["current"]:
    sys.exit(
        "previous is not the outgoing release: %s"
        % json.dumps(state["previous"], sort_keys=True)
    )
PY

if [ "$failures" -ne 0 ]; then
    printf '\nrelease-state plan: FAIL (%d)\n' "$failures" >&2
    exit 1
fi
printf '\nrelease-state plan: OK (4 cases)\n'
