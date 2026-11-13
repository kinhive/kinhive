#!/usr/bin/env bash
# Local smoke test for the release flow (Story 230): starts a throwaway
# registry, pushes two fixture releases and runs the real role against a
# temporary deployment directory on this machine.
#
# It exercises what the plays decide, not the hosts: tag resolution, the record,
# the pre-deploy backup, the idempotent re-deploy, the untagged (latest) deploy,
# the rollback and the manual `.env` record. The fixture stack is two small
# containers that answer /api with 401 and hold a fake node identity, so the
# gate's images and data gates are real; relay and connectionPath need an Iroh
# node and are not part of this run.
#
# Requires docker (the daemon may be remote) and ansible-core.
#
# Usage: infra/tests/release-local.sh
#
#   KINHIVE_TEST_REGISTRY_PORT  registry port on the docker host (default 5055)
#   KINHIVE_TEST_WEB_PORT       web port of the fixture stack (default 3399)
#   KINHIVE_TEST_STATS_PORT     backend port of the fixture stack (default 46897)
#   KINHIVE_TEST_NETNS          container whose network namespace the fixture
#                               joins — set it when the play runs inside a
#                               container and the daemon lives on its host
#   KINHIVE_TEST_KEEP           keep the work directory
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO_ROOT=$(cd "$HERE/../.." && pwd)
REGISTRY_PORT="${KINHIVE_TEST_REGISTRY_PORT:-5055}"
WEB_PORT="${KINHIVE_TEST_WEB_PORT:-3399}"
STATS_PORT="${KINHIVE_TEST_STATS_PORT:-46897}"
NETNS="${KINHIVE_TEST_NETNS:-}"
REGISTRY="127.0.0.1:$REGISTRY_PORT"
REG_NAME="kinhive-release-test-registry"
WORK=$(mktemp -d)
DEPLOY="$WORK/deploy"
SECRETS="$WORK/secrets"

fails=0
ok() { printf 'ok   %s\n' "$*"; }
bad() { printf 'FAIL %s\n' "$*"; fails=$((fails + 1)); }
check() { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1 — expected [$2] got [$3]"; fi; }
state_field() {
    python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(eval(sys.argv[2]))' \
        "$DEPLOY/deploy-state.json" "$1" 2>/dev/null
}
running_digest() { # <backend|web>
    (cd "$DEPLOY" && docker compose -f docker-compose.prod.yml ps -q "$1") | head -n1 |
        xargs -r -I{} docker inspect -f '{{.Image}}' {} |
        xargs -r -I{} docker image inspect -f '{{range .RepoDigests}}{{println .}}{{end}}' {} |
        grep "kinhive-$1@" | head -n1
}
count_backups() { ls -1 "$DEPLOY"/backups/backend-data-*.tar.gz 2>/dev/null | wc -l | tr -d ' '; }

cleanup() {
    (cd "$DEPLOY" && docker compose -f docker-compose.prod.yml down -v >/dev/null 2>&1)
    docker rm -f "$REG_NAME" >/dev/null 2>&1
    if [ -n "${KINHIVE_TEST_KEEP:-}" ]; then
        printf 'work directory kept: %s\n' "$WORK"
    else
        find "$WORK" -mindepth 1 -delete >/dev/null 2>&1
    fi
}
trap cleanup EXIT

mkdir -p "$WORK/bin" "$DEPLOY" "$SECRETS"
printf 'test-admin-token\n' >"$SECRETS/admin.token"
printf 'test-pat\n' >"$SECRETS/pat"
cp "$HERE/ss-shim.sh" "$WORK/bin/ss"
chmod +x "$WORK/bin/ss"

docker rm -f "$REG_NAME" >/dev/null 2>&1
docker run -d --rm --name "$REG_NAME" -p "$REGISTRY_PORT:5000" registry:2 >/dev/null ||
    { printf 'cannot start the fixture registry\n' >&2; exit 1; }
for _ in $(seq 1 40); do
    docker pull -q "$REGISTRY/probe/none:probe" >/dev/null 2>&1 && break
    sleep 0.5
done

build_release() { # <tag> <marker>
    docker build -q -t "$REGISTRY/kinhive-backend:$1" -t "$REGISTRY/kinhive-web:$1" \
        --build-arg "RELEASE=$2" "$HERE/release-fixture" >/dev/null || return 1
    docker push -q "$REGISTRY/kinhive-backend:$1" >/dev/null || return 1
    docker push -q "$REGISTRY/kinhive-web:$1" >/dev/null
}
digest_of() { # <registry>/<repo>:<tag> — the repo@sha256 reference the registry serves
    docker image inspect -f '{{range .RepoDigests}}{{println .}}{{end}}' "$1" |
        grep "^${1%:*}@" | head -n1
}
tag_latest() { # <tag> — move the fixture registry's latest tags to <tag>
    local repo
    for repo in kinhive-backend kinhive-web; do
        docker tag "$REGISTRY/$repo:$1" "$REGISTRY/$repo:latest" &&
            docker push -q "$REGISTRY/$repo:latest" >/dev/null || return 1
    done
}

build_release sha-aaaaaaa a || { printf 'cannot build the fixture release\n' >&2; exit 1; }
build_release sha-bbbbbbb b || { printf 'cannot build the fixture release\n' >&2; exit 1; }
tag_latest sha-aaaaaaa || { printf 'cannot tag the fixture release latest\n' >&2; exit 1; }
A_BACKEND=$(digest_of "$REGISTRY/kinhive-backend:sha-aaaaaaa")
A_WEB=$(digest_of "$REGISTRY/kinhive-web:sha-aaaaaaa")
B_BACKEND=$(digest_of "$REGISTRY/kinhive-backend:sha-bbbbbbb")
B_WEB=$(digest_of "$REGISTRY/kinhive-web:sha-bbbbbbb")
[ -n "$A_BACKEND" ] && [ -n "$A_WEB" ] && [ -n "$B_BACKEND" ] && [ -n "$B_WEB" ] ||
    { printf 'the fixture images carry no repo digest\n' >&2; exit 1; }
printf 'fixtures: A=%s B=%s\n' "${A_BACKEND##*@}" "${B_BACKEND##*@}"

if [ -n "$NETNS" ]; then NET_MODE="container:$NETNS"; else NET_MODE="host"; fi
cat >"$WORK/docker-compose.test.yml" <<EOF
services:
  backend:
    image: \${KINHIVE_BACKEND_IMAGE:-$REGISTRY/kinhive-backend:latest}
    network_mode: "$NET_MODE"
    restart: "no"
    environment:
      IROH_DATA_DIR: /data/iroh
      IROH_BIND_PORT: \${IROH_BIND_PORT:-20000}
      SERVE_PORT: \${BACKEND_STATS_PORT:-46815}
    volumes:
      - backend-data:/data/iroh
  web:
    image: \${KINHIVE_WEB_IMAGE:-$REGISTRY/kinhive-web:latest}
    network_mode: "$NET_MODE"
    restart: "no"
    environment:
      SERVE_PORT: \${WEB_PORT:-3000}

volumes:
  backend-data:
    driver: local
EOF

cat >"$WORK/inventory.yml" <<'EOF'
all:
  children:
    kinhive:
      hosts:
        release-test:
          ansible_connection: local
EOF

play() {
    (cd "$REPO_ROOT/infra" && PATH="$WORK/bin:$PATH" ansible-playbook -i "$WORK/inventory.yml" \
        tests/release-local.yml -e "test_deploy_dir=$DEPLOY" -e "test_compose=$WORK/docker-compose.test.yml" \
        -e "test_registry=$REGISTRY" -e "test_web_port=$WEB_PORT" -e "test_stats_port=$STATS_PORT" \
        -e "test_secret_dir=$SECRETS" "$@" 2>&1)
}

printf '\n== 1. deploy tag sha-aaaaaaa on a host with no record ==\n'
out=$(play -e kinhive_image_tag=sha-aaaaaaa); rc=$?
check "the deploy passes its gates" 0 "$rc"
[ "$rc" -eq 0 ] || printf '%s\n' "$out" | tail -30
check "the record names the tag" sha-aaaaaaa "$(state_field 'd["current"]["tag"]')"
check "the record pins the resolved backend digest" "$A_BACKEND" "$(state_field 'd["current"]["backend_image"]')"
check "a first deploy has no previous release" None "$(state_field 'd["previous"]')"
check "the backend runs the resolved digest" "$A_BACKEND" "$(running_digest backend)"
check "the web runs the resolved digest" "$A_WEB" "$(running_digest web)"
check "a virgin host has nothing to back up" 0 "$(count_backups)"

printf '\n== 2. deploy the same tag again ==\n'
out=$(play -e kinhive_image_tag=sha-aaaaaaa); rc=$?
check "the second deploy passes" 0 "$rc"
printf '%s\n' "$out" | grep -q 'changed=0' && ok "a repeated deploy changes nothing" ||
    bad "a repeated deploy reported changes: $(printf '%s\n' "$out" | grep -E '^release-test' | tail -n1)"
check "the repeated deploy took no backup" 0 "$(count_backups)"

printf '\n== 3. deploy tag sha-bbbbbbb ==\n'
out=$(play -e kinhive_image_tag=sha-bbbbbbb); rc=$?
check "the deploy passes its gates" 0 "$rc"
[ "$rc" -eq 0 ] || printf '%s\n' "$out" | tail -30
check "the record moves to the new tag" sha-bbbbbbb "$(state_field 'd["current"]["tag"]')"
check "the previous release is the replaced tag" sha-aaaaaaa "$(state_field 'd["previous"]["tag"]')"
check "the previous release keeps its digests" "$A_BACKEND" "$(state_field 'd["previous"]["backend_image"]')"
check "the backend runs the new digest" "$B_BACKEND" "$(running_digest backend)"
check "the deploy backed the data volume up" 1 "$(count_backups)"

printf '\n== 3b. --check resolves the plan and changes nothing ==\n'
record_sum=$(sha256sum "$DEPLOY/deploy-state.json" | cut -d' ' -f1)
record_stamp=$(stat -c '%Y' "$DEPLOY/deploy-state.json")
backend_cid=$(cd "$DEPLOY" && docker compose -f docker-compose.prod.yml ps -q backend)
web_cid=$(cd "$DEPLOY" && docker compose -f docker-compose.prod.yml ps -q web)
backups_before=$(count_backups)
out=$(play -e kinhive_image_tag=sha-aaaaaaa --check); rc=$?
check "the check run exits 0" 0 "$rc"
[ "$rc" -eq 0 ] || printf '%s\n' "$out" | tail -30
printf '%s\n' "$out" | grep -q 'deploying sha-aaaaaaa (tag)' && ok "the check run reports the plan" ||
    bad "the check run does not report the plan: $(printf '%s\n' "$out" | grep -m1 'deploying' || printf '%s\n' "$out" | tail -5)"
printf '%s\n' "$out" | grep -q -- "$B_BACKEND -> $A_BACKEND" && ok "the plan names the running and the incoming digest" ||
    bad "the plan does not name both digests: $(printf '%s\n' "$out" | grep -m1 -- '->')"
printf '%s\n' "$out" | grep -q 'check mode: the plan above is a preview' && ok "the check run says it stopped after the plan" ||
    bad "the check run does not say it stopped after the plan"
check "the record is byte-identical after the check run" "$record_sum" "$(sha256sum "$DEPLOY/deploy-state.json" | cut -d' ' -f1)"
check "the record was not rewritten by the check run" "$record_stamp" "$(stat -c '%Y' "$DEPLOY/deploy-state.json")"
check "the backend container was not recreated" "$backend_cid" "$(cd "$DEPLOY" && docker compose -f docker-compose.prod.yml ps -q backend)"
check "the web container was not recreated" "$web_cid" "$(cd "$DEPLOY" && docker compose -f docker-compose.prod.yml ps -q web)"
check "the check run took no backup" "$backups_before" "$(count_backups)"
check "the record still names the deployed tag" sha-bbbbbbb "$(state_field 'd["current"]["tag"]')"

printf '\n== 3c. a rollback preview reports the plan and changes nothing ==\n'
out=$(play -e kinhive_rollback=true --check); rc=$?
check "the rollback preview exits 0" 0 "$rc"
printf '%s\n' "$out" | grep -q 'deploying sha-aaaaaaa (rollback)' && ok "the rollback preview reports the plan" ||
    bad "the rollback preview does not report the plan: $(printf '%s\n' "$out" | grep -m1 'deploying' || printf '%s\n' "$out" | tail -5)"
check "the rollback preview leaves the record byte-identical" "$record_sum" "$(sha256sum "$DEPLOY/deploy-state.json" | cut -d' ' -f1)"
check "the rollback preview leaves the backend container in place" "$backend_cid" "$(cd "$DEPLOY" && docker compose -f docker-compose.prod.yml ps -q backend)"

printf '\n== 3d. a check run still fails on a tag that cannot be resolved ==\n'
out=$(play -e kinhive_image_tag=sha-missing --check); rc=$?
[ "$rc" -ne 0 ] && ok "the check run fails on an unresolvable tag" || bad "the check run passed on an unresolvable tag"
printf '%s\n' "$out" | grep -qi 'cannot pull' && ok "the failure names the tag it could not resolve" ||
    bad "the failure does not name the tag: $(printf '%s\n' "$out" | grep -iE 'fatal|msg' | tail -n3)"
check "the failed check run leaves the record byte-identical" "$record_sum" "$(sha256sum "$DEPLOY/deploy-state.json" | cut -d' ' -f1)"
check "the failed check run leaves the backend container in place" "$backend_cid" "$(cd "$DEPLOY" && docker compose -f docker-compose.prod.yml ps -q backend)"

printf '\n== 4. roll back ==\n'
out=$(play -e kinhive_rollback=true); rc=$?
check "the rollback passes its gates" 0 "$rc"
[ "$rc" -eq 0 ] || printf '%s\n' "$out" | tail -30
check "the record moves back to the previous tag" sha-aaaaaaa "$(state_field 'd["current"]["tag"]')"
check "the rollback records the release it left" sha-bbbbbbb "$(state_field 'd["previous"]["tag"]')"
check "the backend runs the rolled-back digest" "$A_BACKEND" "$(running_digest backend)"
check "the rollback backed the data volume up" 2 "$(count_backups)"

printf '\n== 5. a failed backup stops the deploy before anything is replaced ==\n'
out=$(play -e kinhive_image_tag=sha-bbbbbbb -e kinhive_backup_image=alpine:does-not-exist); rc=$?
[ "$rc" -ne 0 ] && ok "the deploy aborts" || bad "a failed backup did not stop the deploy"
printf '%s\n' "$out" | grep -qi 'backup of the data volume failed' && ok "the failure names the backup" ||
    bad "the failure does not name the backup: $(printf '%s\n' "$out" | grep -iE 'fatal|msg' | tail -n3)"
check "the containers still run the old release" "$A_BACKEND" "$(running_digest backend)"
check "the record still names the old release" sha-aaaaaaa "$(state_field 'd["current"]["tag"]')"
(cd "$DEPLOY" && docker compose -f docker-compose.prod.yml ps --status running --services) | grep -qx backend &&
    ok "the backend was brought back up" || bad "the backend was left stopped"

printf '\n== 6. back to sha-bbbbbbb, then an untagged deploy resolves latest ==\n'
out=$(play -e kinhive_image_tag=sha-bbbbbbb); rc=$?
check "the deploy passes its gates" 0 "$rc"
out=$(play); rc=$?
check "the latest deploy passes its gates" 0 "$rc"
[ "$rc" -eq 0 ] || printf '%s\n' "$out" | tail -30
check "the latest deploy records the tag" latest "$(state_field 'd["current"]["tag"]')"
printf '%s\n' "$out" | grep -q 'deploying latest (tag)' && ok "the plan reports a tag deploy" ||
    bad "the plan does not report a tag deploy: $(printf '%s\n' "$out" | grep -m1 'deploying')"
check "the latest deploy runs the digest latest resolves to" "$A_BACKEND" "$(state_field 'd["current"]["backend_image"]')"
check "the backend runs the resolved digest" "$A_BACKEND" "$(running_digest backend)"
check "the latest deploy records the replaced release" sha-bbbbbbb "$(state_field 'd["previous"]["tag"]')"

printf '\n== 7. latest moves: an untagged deploy follows it ==\n'
tag_latest sha-bbbbbbb && ok "moved the fixture latest tag" || bad "cannot move the latest tag"
out=$(play); rc=$?
check "the moved-latest deploy passes its gates" 0 "$rc"
[ "$rc" -eq 0 ] || printf '%s\n' "$out" | tail -30
check "the record follows latest to the new digest" "$B_BACKEND" "$(state_field 'd["current"]["backend_image"]')"
check "the backend runs the new digest" "$B_BACKEND" "$(running_digest backend)"
out=$(play); rc=$?
printf '%s\n' "$out" | grep -q 'changed=0' && ok "re-deploying latest changes nothing" ||
    bad "a repeated latest deploy reported changes: $(printf '%s\n' "$out" | grep -E '^release-test' | tail -n1)"

printf '\n== 8. release-state.sh pin writes the host record ==\n'
out=$(bash "$REPO_ROOT/scripts/release-state.sh" pin --dir "$DEPLOY" \
    --backend-repo "$REGISTRY/kinhive-backend" --web-repo "$REGISTRY/kinhive-web"); rc=$?
check "pin resolves and records latest" 0 "$rc"
[ "$rc" -eq 0 ] || printf '%s\n' "$out" | tail -10
check "the .env records the backend digest" "KINHIVE_BACKEND_IMAGE=$B_BACKEND" \
    "$(grep '^KINHIVE_BACKEND_IMAGE=' "$DEPLOY/.env")"
check "the .env records the web digest" "KINHIVE_WEB_IMAGE=$B_WEB" \
    "$(grep '^KINHIVE_WEB_IMAGE=' "$DEPLOY/.env")"
check "pin keeps the other .env lines" "IROH_BIND_PORT=20000" \
    "$(grep '^IROH_BIND_PORT=' "$DEPLOY/.env")"
out=$("$REPO_ROOT/scripts/deploy-gate.sh" --dir "$DEPLOY" --only images); rc=$?
check "the images gate accepts the recorded release" 0 "$rc"
[ "$rc" -eq 0 ] || printf '%s\n' "$out" | tail -6

printf '\n== 8b. the images gate fails when the host records no digest ==\n'
cp "$DEPLOY/.env" "$DEPLOY/.env.record"
mv "$DEPLOY/deploy-state.json" "$DEPLOY/deploy-state.json.record"
grep -v '^KINHIVE_' "$DEPLOY/.env.record" >"$DEPLOY/.env"
out=$("$REPO_ROOT/scripts/deploy-gate.sh" --dir "$DEPLOY" --only images); rc=$?
check "the images gate fails without a host record" 1 "$rc"
printf '%s\n' "$out" | grep -q 'records no image' && ok "the failure names the missing record" ||
    bad "the failure does not name the missing record: $(printf '%s\n' "$out" | tail -3)"
mv "$DEPLOY/deploy-state.json.record" "$DEPLOY/deploy-state.json"
mv "$DEPLOY/.env.record" "$DEPLOY/.env"

printf '\n== 9. the status play prints the record ==\n'
out=$(cd "$REPO_ROOT/infra" && PATH="$WORK/bin:$PATH" ansible-playbook -i "$WORK/inventory.yml" \
    playbooks/release-status.yml -e "kinhive_dir=$DEPLOY" 2>&1)
printf '%s\n' "$out" | grep -q "current latest ($B_BACKEND)" && ok "status prints the current release" ||
    bad "status did not print the record: $(printf '%s\n' "$out" | grep -A2 'Report the release' | tail -3)"
printf '%s\n' "$out" | grep -q 'previous latest' && ok "status prints the previous release" ||
    bad "status did not print the previous release"

printf '\n%d failure(s)\n' "$fails"
exit $([ "$fails" -eq 0 ] && echo 0 || echo 1)
