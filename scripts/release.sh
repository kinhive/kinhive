#!/usr/bin/env bash
# Deploy published images to the Kinhive hosts, roll the previous release back,
# or print what each host runs (Story 230). Wraps the Ansible plays in
# infra/playbooks; the host data stays in the private inventory.
#
# Usage:
#   scripts/release.sh deploy [<tag>] [--limit <hosts>] [--check]
#   scripts/release.sh rollback       [--limit <hosts>] [--check]
#   scripts/release.sh status         [--limit <hosts>]
#
#   deploy without a tag deploys `latest`, the newest published images — the
#   normal release. Pass a tag CI published for both images (`sha-<short>`, a
#   branch tag) to pin that build. The play resolves the tag to a digest on each
#   host, backs up the data volume, recreates the stack, runs the deploy gate and
#   records the release with the one it replaced; the repository records no
#   digests (docs/10-deployment.md § Releasing images).
#
#   --limit  run on a subset of the inventory (Ansible --limit).
#   --check  preview: resolve the tag on each host and print the plan, then stop
#            on that host. No backup, no container recreated, no record written.
#
# Inventory: MIKRUS_INVENTORY (default <private-inventory>).
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INVENTORY="${MIKRUS_INVENTORY:-<private-inventory>}"

die() { printf 'release: %s\n' "$*" >&2; exit 1; }

usage() {
    sed -n '2,22p' "$0" >&2
    exit 2
}

COMMAND="${1:-}"
[ $# -gt 0 ] && shift

TAG=""
LIMIT=()
CHECK=()
case "$COMMAND" in
    deploy)
        case "${1:-}" in
            "" | -*) TAG=latest ;;
            *)
                TAG="$1"
                shift
                ;;
        esac
        ;;
    rollback | status) ;;
    -h | --help | "") usage ;;
    *) die "unknown command: $COMMAND" ;;
esac

while [ $# -gt 0 ]; do
    case "$1" in
        --limit)
            LIMIT=(--limit "${2:?--limit needs a value}")
            shift 2
            ;;
        --check) CHECK=(--check) && shift ;;
        -h | --help) usage ;;
        *) die "unknown argument: $1" ;;
    esac
done

case "$TAG" in
    "") ;;
    *@* | *:* | */*) die "not an image tag: '$TAG' (the host records the digest; the play never takes one)" ;;
    *[!A-Za-z0-9._-]*) die "not an image tag: '$TAG'" ;;
esac

[ -f "$INVENTORY" ] || die "inventory not found: $INVENTORY (set MIKRUS_INVENTORY)"

play() {
    (cd "$REPO_ROOT/infra" && ansible-playbook -i "$INVENTORY" "$@" ${LIMIT[@]+"${LIMIT[@]}"})
}

case "$COMMAND" in
    deploy) play playbooks/deploy.yml -e "kinhive_image_tag=$TAG" ${CHECK[@]+"${CHECK[@]}"} ;;
    rollback) play playbooks/rollback.yml ${CHECK[@]+"${CHECK[@]}"} ;;
    status) play playbooks/release-status.yml ;;
esac
