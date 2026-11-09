#!/usr/bin/env bash
# Guards the two image references the repository still owns:
# - docker-compose.prod.yml must default the application services to the
#   published `:latest` tags, never to a digest or another tag. What a host runs
#   is recorded on the host (its .env and deploy-state.json); the repository
#   records no release digests, so no release needs a pin-bump commit
#   (docs/10-deployment.md § Images).
# - the devcontainer image's pnpm pin must equal `packageManager` in package.json.
#
# Usage: check-image-pins.sh
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPOSE="$REPO_ROOT/docker-compose.prod.yml"
DEVCONTAINER_DOCKERFILE="$REPO_ROOT/.devcontainer/Dockerfile"
ROOT_PACKAGE_JSON="$REPO_ROOT/package.json"

fail() {
    printf 'check-image-pins: %s\n' "$*" >&2
    exit 1
}

expected_defaults="KINHIVE_BACKEND_IMAGE=ghcr.io/kinhive/kinhive-backend:latest
KINHIVE_WEB_IMAGE=ghcr.io/kinhive/kinhive-web:latest"
compose_defaults=$(sed -n 's/^ *image: ${KINHIVE_\(BACKEND\|WEB\)_IMAGE:-\(.*\)}$/KINHIVE_\1_IMAGE=\2/p' "$COMPOSE" | sort)

[ -n "$compose_defaults" ] || fail "no KINHIVE_*_IMAGE defaults found in docker-compose.prod.yml"
if [ "$compose_defaults" != "$expected_defaults" ]; then
    printf 'check-image-pins: the compose image defaults must be the published :latest tags —\n' >&2
    printf 'a host records the digest it runs in .env/deploy-state.json, the repository records none:\n' >&2
    diff -u <(printf '%s\n' "$expected_defaults") <(printf '%s\n' "$compose_defaults") >&2
    exit 1
fi

printf 'check-image-pins: compose defaults OK (published :latest)\n'

image_pnpm=$(sed -n 's/^ARG PNPM_VERSION=\(.*\)$/\1/p' "$DEVCONTAINER_DOCKERFILE")
pinned_pnpm=$(sed -n 's/.*"packageManager": *"pnpm@\([^"]*\)".*/\1/p' "$ROOT_PACKAGE_JSON")

[ -n "$image_pnpm" ] || fail "no PNPM_VERSION default in .devcontainer/Dockerfile"
[ -n "$pinned_pnpm" ] || fail 'no "packageManager": "pnpm@<version>" in package.json'

if [ "$image_pnpm" != "$pinned_pnpm" ]; then
    fail "devcontainer pnpm pin ($image_pnpm) disagrees with package.json packageManager ($pinned_pnpm)"
fi

printf 'check-image-pins: pnpm pin OK (%s)\n' "$pinned_pnpm"
