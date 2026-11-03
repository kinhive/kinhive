#!/usr/bin/env bash
# Keeps the recorded image pins in sync: the digest-pinned references in
# docker-compose.prod.yml and the ```dotenv block of docs/10-deployment.md
# § Images must carry the same two values, and both must be digests.
# The devcontainer image's pnpm pin must equal `packageManager` in package.json.
#
# Usage: check-image-pins.sh
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPOSE="$REPO_ROOT/docker-compose.prod.yml"
DOC="$REPO_ROOT/docs/10-deployment.md"
DEVCONTAINER_DOCKERFILE="$REPO_ROOT/.devcontainer/Dockerfile"
ROOT_PACKAGE_JSON="$REPO_ROOT/package.json"

fail() {
    printf 'check-image-pins: %s\n' "$*" >&2
    exit 1
}

compose_pins=$(sed -n 's/^ *image: ${KINHIVE_\(BACKEND\|WEB\)_IMAGE:-\(.*\)}$/KINHIVE_\1_IMAGE=\2/p' "$COMPOSE" | sort)
doc_pins=$(awk '/^```dotenv$/{inside=1; next} /^```$/{inside=0} inside' "$DOC" |
    grep -E '^KINHIVE_(BACKEND|WEB)_IMAGE=' | sort)

[ -n "$compose_pins" ] || fail "no digest pins found in docker-compose.prod.yml"
[ -n "$doc_pins" ] || fail "no dotenv pin block found in docs/10-deployment.md § Images"

while IFS= read -r pin; do
    case "${pin#*=}" in
        *@sha256:*) ;;
        *) fail "pin is not a digest: $pin" ;;
    esac
done <<<"$compose_pins"

if [ "$compose_pins" != "$doc_pins" ]; then
    printf 'check-image-pins: the compose pins and the documented pins disagree:\n' >&2
    diff -u <(printf '%s\n' "$doc_pins") <(printf '%s\n' "$compose_pins") >&2
    exit 1
fi

printf 'check-image-pins: OK\n%s\n' "$compose_pins"

image_pnpm=$(sed -n 's/^ARG PNPM_VERSION=\(.*\)$/\1/p' "$DEVCONTAINER_DOCKERFILE")
pinned_pnpm=$(sed -n 's/.*"packageManager": *"pnpm@\([^"]*\)".*/\1/p' "$ROOT_PACKAGE_JSON")

[ -n "$image_pnpm" ] || fail "no PNPM_VERSION default in .devcontainer/Dockerfile"
[ -n "$pinned_pnpm" ] || fail 'no "packageManager": "pnpm@<version>" in package.json'

if [ "$image_pnpm" != "$pinned_pnpm" ]; then
    fail "devcontainer pnpm pin ($image_pnpm) disagrees with package.json packageManager ($pinned_pnpm)"
fi

printf 'check-image-pins: pnpm pin OK (%s)\n' "$pinned_pnpm"
