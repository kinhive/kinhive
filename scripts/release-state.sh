#!/usr/bin/env bash
# Release record for a Kinhive host: resolves a named image tag to the digests
# of one release, writes them into a deployment's .env, plans a deploy or a
# rollback, and takes the pre-deploy backup of the data volume. The Ansible role
# is the main caller (`infra/roles/kinhive`); `scripts/release.sh` drives the
# plays, and `pin` serves a manual stack.
#
# Usage:
#   release-state.sh plan --dir <deployment dir> [--state <path>]
#                         (--tag <tag> | --rollback | --backend-image <ref> --web-image <ref>)
#                         [--backend-repo <repo> --web-repo <repo>]
#   release-state.sh pin --dir <deployment dir>
#                        --backend-repo <repo> --web-repo <repo> [--tag <tag>]
#   release-state.sh backup --dir <deployment dir> [--backup-dir <dir>]
#                           [--keep <n>] [--image <image>]
#   release-state.sh show [--state <path>]
#
# `pin` resolves the tag (default `latest`) on this host and writes the two
# digest references into <dir>/.env, which is the release a manual stack records.
#
# `plan` prints one JSON document on stdout:
#   action    deploy | skip            skip means the running stack already is
#                                      the requested release: no backup, no
#                                      recreate, no state change
#   mode      tag | rollback | pinned
#   reason    one line, meant for the play output
#   incoming  {tag, backend_image, web_image} — the release to run
#   outgoing  {tag, backend_image, web_image, deployed_at} | null
#   running   {backend_image, web_image} | null
#   state     the record to write once the deploy passed its gates
#
# Exit codes: 0 ok, 2 usage, 3 nothing to roll back to, 4 unusable state file or
# backup, 5 the tag could not be resolved to a digest.
set -euo pipefail

DIR=""
STATE=""
TAG=""
MODE=""
BACKEND_IMAGE=""
WEB_IMAGE=""
BACKEND_REPO=""
WEB_REPO=""
BACKUP_DIR=""
KEEP=5
BACKUP_IMAGE="alpine:3"
COMMAND="${1:-}"
[ $# -gt 0 ] && shift

die() { printf 'release-state: %s\n' "$*" >&2; exit "${2:-2}"; }

usage() {
    sed -n '2,33p' "$0" >&2
    exit 2
}

while [ $# -gt 0 ]; do
    case "$1" in
        --dir) DIR="${2:?--dir needs a value}"; shift 2 ;;
        --state) STATE="${2:?--state needs a value}"; shift 2 ;;
        --tag) TAG="${2:?--tag needs a value}"; shift 2 ;;
        --rollback) MODE=rollback; shift ;;
        --backend-image) BACKEND_IMAGE="${2:?--backend-image needs a value}"; shift 2 ;;
        --web-image) WEB_IMAGE="${2:?--web-image needs a value}"; shift 2 ;;
        --backend-repo) BACKEND_REPO="${2:?--backend-repo needs a value}"; shift 2 ;;
        --web-repo) WEB_REPO="${2:?--web-repo needs a value}"; shift 2 ;;
        --backup-dir) BACKUP_DIR="${2:?--backup-dir needs a value}"; shift 2 ;;
        --keep) KEEP="${2:?--keep needs a value}"; shift 2 ;;
        --image) BACKUP_IMAGE="${2:?--image needs a value}"; shift 2 ;;
        -h | --help) usage ;;
        *) die "unknown argument: $1" ;;
    esac
done

compose() { (cd "$DIR" && docker compose -f "$DIR/docker-compose.prod.yml" "$@"); }
container_of() { compose ps -q "$1" 2>/dev/null | head -n1; }

is_digest_ref() { case "$1" in *@sha256:?*) return 0 ;; esac; return 1; }

# repository_digest <image id or reference> <repo> — the repo@sha256: digest the
# local image carries for <repo>, empty when it has none (a locally built image
# never went through a registry).
repository_digest() {
    local reference="$1" repo="$2" candidate
    while IFS= read -r candidate; do
        case "$candidate" in
            "$repo"@*) printf '%s' "$candidate"; return 0 ;;
        esac
    done <<<"$(docker image inspect -f '{{range .RepoDigests}}{{println .}}{{end}}' "$reference" 2>/dev/null)"
}

# running_digest <service> <repo> — what the running container actually is.
running_digest() {
    local service="$1" repo="$2" cid image_id
    cid=$(container_of "$service")
    [ -n "$cid" ] || return 0
    image_id=$(docker inspect -f '{{.Image}}' "$cid" 2>/dev/null)
    [ -n "$image_id" ] || return 0
    repository_digest "$image_id" "$repo"
}

# resolve_tag <repo> <tag> — pull the tag and print the digest reference it
# resolves to on this host. The pull is what makes the resolution current: a
# moved tag resolves to the digest it points at now, and that digest is what the
# host gets pinned to.
resolve_tag() {
    local repo="$1" tag="$2" ref resolved
    case "$tag" in
        "" | *@* | *:* | */*) die "not an image tag: '$tag'" 2 ;;
        *[!A-Za-z0-9._-]*) die "not an image tag: '$tag'" 2 ;;
    esac
    ref="$repo:$tag"
    docker pull -q "$ref" >/dev/null 2>&1 || die "cannot pull $ref" 5
    resolved=$(repository_digest "$ref" "$repo")
    [ -n "$resolved" ] || die "$ref pulled but carries no digest for $repo" 5
    printf '%s' "$resolved"
}

# read_state <path> — the parsed record, `{}` when the file does not exist yet.
read_state() {
    local path="$1"
    if [ ! -f "$path" ]; then
        printf '{}'
        return 0
    fi
    python3 - "$path" <<'PY'
import json
import sys

path = sys.argv[1]
try:
    with open(path, encoding="utf-8") as handle:
        text = handle.read().strip()
except OSError as error:
    sys.exit(f"release-state: cannot read {path}: {error}")
if not text:
    print("{}")
    sys.exit(0)
try:
    record = json.loads(text)
except json.JSONDecodeError as error:
    sys.exit(f"release-state: {path} is not valid JSON ({error}); fix or remove it")
if not isinstance(record, dict):
    sys.exit(f"release-state: {path} does not hold a JSON object")
print(json.dumps(record))
PY
}

# write_env_images <env file> <backend image> <web image> — replace the two
# KINHIVE_*_IMAGE lines in place, keep every other line, mode 0600.
write_env_images() {
    local env_file="$1"
    ENV_BACKEND="$2" ENV_WEB="$3" python3 - "$env_file" <<'PY'
import os
import sys

path = sys.argv[1]
wanted = {
    "KINHIVE_BACKEND_IMAGE": os.environ["ENV_BACKEND"],
    "KINHIVE_WEB_IMAGE": os.environ["ENV_WEB"],
}
lines = []
if os.path.exists(path):
    with open(path, encoding="utf-8") as handle:
        lines = handle.read().splitlines()
written = set()
output = []
for line in lines:
    name = line.split("=", 1)[0].strip()
    if "=" in line and not line.lstrip().startswith("#") and name in wanted:
        output.append(f"{name}={wanted[name]}")
        written.add(name)
    else:
        output.append(line)
for name, value in wanted.items():
    if name not in written:
        output.append(f"{name}={value}")
tmp = path + ".tmp"
with open(tmp, "w", encoding="utf-8") as handle:
    handle.write("\n".join(output) + "\n")
os.chmod(tmp, 0o600)
os.replace(tmp, path)
PY
}

pin() {
    [ -n "$DIR" ] || die "pin needs --dir"
    [ -d "$DIR" ] || die "deployment directory not found: $DIR"
    [ -n "$BACKEND_REPO" ] && [ -n "$WEB_REPO" ] ||
        die "pin needs --backend-repo and --web-repo"
    local tag="${TAG:-latest}" env_file
    env_file="$DIR/.env"
    printf 'release-state: resolving %s\n' "$tag" >&2
    BACKEND_IMAGE=$(resolve_tag "$BACKEND_REPO" "$tag") || exit $?
    WEB_IMAGE=$(resolve_tag "$WEB_REPO" "$tag") || exit $?
    write_env_images "$env_file" "$BACKEND_IMAGE" "$WEB_IMAGE"
    printf 'release-state: recorded %s (%s) and %s (%s) in %s\n' \
        "$BACKEND_IMAGE" "$BACKEND_REPO" "$WEB_IMAGE" "$WEB_REPO" "$env_file"
}

plan() {
    [ -n "$DIR" ] || die "plan needs --dir"
    [ -d "$DIR" ] || die "deployment directory not found: $DIR"
    STATE="${STATE:-$DIR/deploy-state.json}"

    local state_json action_tag="" backend_running="" web_running="" now
    state_json=$(read_state "$STATE") || exit $?

    case "$MODE" in
        rollback)
            [ -z "$TAG" ] && [ -z "$BACKEND_IMAGE" ] && [ -z "$WEB_IMAGE" ] ||
                die "--rollback cannot be combined with --tag or explicit image references"
            python3 - "$state_json" >/dev/null <<'PY' || die "no previous release recorded in $STATE — nothing to roll back to" 3
import json
import sys

previous = json.loads(sys.argv[1]).get("previous")
if not previous or not previous.get("backend_image") or not previous.get("web_image"):
    sys.exit(3)
PY
            ;;
        *)
            if [ -n "$TAG" ]; then
                [ -z "$BACKEND_IMAGE" ] && [ -z "$WEB_IMAGE" ] ||
                    die "--tag cannot be combined with --backend-image/--web-image"
                [ -n "$BACKEND_REPO" ] && [ -n "$WEB_REPO" ] ||
                    die "--tag needs --backend-repo and --web-repo"
                printf 'release-state: resolving %s\n' "$TAG" >&2
                BACKEND_IMAGE=$(resolve_tag "$BACKEND_REPO" "$TAG") || exit $?
                WEB_IMAGE=$(resolve_tag "$WEB_REPO" "$TAG") || exit $?
                action_tag="$TAG"
                MODE=tag
            else
                [ -n "$BACKEND_IMAGE" ] && [ -n "$WEB_IMAGE" ] ||
                    die "plan needs --tag, --rollback or both --backend-image/--web-image"
            fi
            is_digest_ref "$BACKEND_IMAGE" || die "not a digest reference: $BACKEND_IMAGE"
            is_digest_ref "$WEB_IMAGE" || die "not a digest reference: $WEB_IMAGE"
            ;;
    esac

    if [ -n "$BACKEND_REPO" ] && [ -n "$WEB_REPO" ]; then
        backend_running=$(running_digest backend "$BACKEND_REPO") || true
        web_running=$(running_digest web "$WEB_REPO") || true
    fi

    now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
    python3 - "$state_json" "${MODE:-pinned}" "$action_tag" "$BACKEND_IMAGE" "$WEB_IMAGE" \
        "$backend_running" "$web_running" "$now" <<'PY'
import json
import sys

(state_json, mode, tag, backend_image, web_image,
 backend_running, web_running, now) = sys.argv[1:9]
state = json.loads(state_json)

running = None
if backend_running and web_running:
    running = {"backend_image": backend_running, "web_image": web_running}

if mode == "rollback":
    previous = state["previous"]
    incoming = {"tag": previous.get("tag"),
                "backend_image": previous["backend_image"],
                "web_image": previous["web_image"]}
else:
    incoming = {"tag": tag or None,
                "backend_image": backend_image,
                "web_image": web_image}

current = state.get("current")
previous = state.get("previous")


def same(left, right):
    return bool(left) and bool(right) and (
        left.get("backend_image") == right.get("backend_image")
        and left.get("web_image") == right.get("web_image"))


def entry(source, tag, deployed_at):
    return {"tag": tag,
            "backend_image": source["backend_image"],
            "web_image": source["web_image"],
            "deployed_at": deployed_at}


if same(incoming, running):
    action = "skip"
else:
    action = "deploy"

outgoing = None
if same(current, running):
    outgoing = current
elif running:
    outgoing = entry(running, None, None)
elif current:
    outgoing = current

if action == "skip":
    if same(current, incoming) and (current or {}).get("tag") == incoming.get("tag"):
        new_state = state
    else:
        new_state = {"version": 1,
                     "current": entry(incoming, incoming.get("tag"),
                                      (current or {}).get("deployed_at") or now),
                     "previous": previous,
                     "updated_at": now}
    reason = "already running %s" % (incoming.get("tag") or incoming["backend_image"])
else:
    new_state = {"version": 1,
                 "current": entry(incoming, incoming.get("tag"), now),
                 "previous": outgoing,
                 "updated_at": now}
    reason = "deploying %s" % (incoming.get("tag") or incoming["backend_image"])

print(json.dumps({"action": action, "mode": mode, "reason": reason,
                  "incoming": incoming, "outgoing": outgoing, "running": running,
                  "state": new_state}))
PY
}

backup() {
    [ -n "$DIR" ] || die "backup needs --dir"
    [ -d "$DIR" ] || die "deployment directory not found: $DIR"
    BACKUP_DIR="${BACKUP_DIR:-$DIR/backups}"
    case "$KEEP" in '' | *[!0-9]*) die "--keep expects a number" ;; esac

    local volume cid mounted archive name listing files
    volume=$(compose config --format json 2>/dev/null | python3 -c '
import json
import sys

volumes = (json.load(sys.stdin).get("volumes") or {})
print((volumes.get("backend-data") or {}).get("name") or "")
') || die "cannot read the compose file's volumes" 4
    [ -n "$volume" ] || die "the compose file declares no backend-data volume" 4
    if ! docker volume inspect "$volume" >/dev/null 2>&1; then
        printf 'release-state: volume %s does not exist yet — nothing to back up\n' "$volume"
        return 0
    fi

    cid=$(container_of backend)
    if [ -n "$cid" ]; then
        mounted=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/data/iroh"}}{{.Type}}:{{.Name}}{{end}}{{end}}' "$cid" 2>/dev/null)
        if [ "$mounted" != "volume:$volume" ]; then
            die "the running backend keeps its state at ${mounted:-nothing} instead of the volume $volume; refusing to archive the wrong tree" 4
        fi
        if [ "$(docker inspect -f '{{.State.Running}}' "$cid" 2>/dev/null)" = true ]; then
            compose stop backend >/dev/null
        fi
    fi

    mkdir -p "$BACKUP_DIR"
    chmod 700 "$BACKUP_DIR"
    name="backend-data-$(date -u +%Y%m%dT%H%M%SZ).tar.gz"
    archive="$BACKUP_DIR/$name"

    # Streamed out of a read-only mount: the archive lands where this runs, so
    # the caller's filesystem and the docker daemon need not be the same host.
    # `--log-driver none`: the archive streams over stdout, and the default
    # json-file driver would keep a second full copy of it on the host disk.
    if ! docker run --rm --network none --log-driver none -v "$volume":/data:ro "$BACKUP_IMAGE" \
        tar -czf - -C /data . >"$archive"; then
        rm -f "$archive"
        die "archiving volume $volume failed" 4
    fi
    [ -s "$archive" ] || die "the archive $archive is empty" 4

    listing=$(docker run --rm -i --network none --log-driver none "$BACKUP_IMAGE" tar -tzf - <"$archive" 2>/dev/null) ||
        die "the archive $archive cannot be read back" 4
    files=$(printf '%s\n' "$listing" | grep -cv '/$' || true)
    if [ "$files" -eq 0 ]; then
        rm -f "$archive"
        printf 'release-state: volume %s holds no files yet — nothing to back up\n' "$volume"
        return 0
    fi
    printf '%s\n' "$listing" | grep -qE '(^|/)secret\.key$' ||
        die "the archive $archive does not hold secret.key (the node identity) — refusing to deploy" 4

    # Keep the newest archives only; the names sort by their UTC timestamp.
    ls -1 "$BACKUP_DIR"/backend-data-*.tar.gz 2>/dev/null | sort -r | tail -n "+$((KEEP + 1))" |
        while IFS= read -r old; do rm -f "$old"; done

    printf 'release-state: backed up %s to %s (%s files, %s)\n' \
        "$volume" "$archive" "$files" "$(du -h "$archive" | cut -f1)"
}

show() {
    STATE="${STATE:-${DIR:+$DIR/deploy-state.json}}"
    [ -n "$STATE" ] || die "show needs --state or --dir"
    if [ -f "$STATE" ]; then
        read_state "$STATE" | python3 -m json.tool
    else
        printf 'release-state: %s does not exist yet\n' "$STATE" >&2
        printf '{}\n'
    fi
}

case "$COMMAND" in
    plan) plan ;;
    pin) pin ;;
    backup) backup ;;
    show) show ;;
    *) usage ;;
esac
