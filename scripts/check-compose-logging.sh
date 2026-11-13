#!/usr/bin/env bash
# scripts/check-compose-logging.sh [compose-file...]
#
# Every service in the compose files must bound its container log. The default
# `json-file` driver grows until the disk fills, which on a small VPS turns a
# long-running deployment into a slow disk failure — the failure mode a beta
# trial would hit first.
#
# A service is compliant when it declares
#   logging:
#     options:
#       max-size: <size>
#       max-file: "<count>"
# on the service itself. Compose has no top-level `logging:` key, so the
# per-service form is the only one that works and this script requires it.
#
# Usage: check-compose-logging.sh [file...]   (default: both repo compose files)
# Exit 0 when every service is bounded, 1 naming each service that is not.
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [ "$#" -gt 0 ]; then
    files=("$@")
else
    files=("$REPO_ROOT/docker-compose.yml" "$REPO_ROOT/docker-compose.prod.yml")
fi

failures=0
checked=0

# check_service <file> <service> <block-file>
# The block is the service's own indented body, written to a temp file by awk so
# multi-line values survive.
check_service() {
    local file="$1" service="$2" block_file="$3"
    checked=$((checked + 1))
    local where="${file#"$REPO_ROOT"/}"

    if ! grep -qE '^ {4}logging:[[:space:]]*$' "$block_file"; then
        printf 'check-compose-logging: %s: service %s has no logging: block\n' \
            "$where" "$service" >&2
        failures=$((failures + 1))
        return
    fi

    # Only the lines under `logging:` count, so a stray max-size elsewhere in
    # the service cannot satisfy the check.
    local logging_block
    logging_block="$(awk '
        /^ {4}logging:[[:space:]]*$/ { inside = 1; next }
        inside && /^ {0,4}[^ ]/ { inside = 0 }
        inside { print }
    ' "$block_file")"

    if ! printf '%s\n' "$logging_block" | grep -qE '^ {6}options:[[:space:]]*$'; then
        printf 'check-compose-logging: %s: service %s declares logging: without options:\n' \
            "$where" "$service" >&2
        failures=$((failures + 1))
        return
    fi
    if ! printf '%s\n' "$logging_block" | grep -qE '^ {8}max-size:[[:space:]]*[^[:space:]]'; then
        printf 'check-compose-logging: %s: service %s declares no max-size\n' \
            "$where" "$service" >&2
        failures=$((failures + 1))
        return
    fi
    if ! printf '%s\n' "$logging_block" | grep -qE '^ {8}max-file:[[:space:]]*"?[0-9]+"?[[:space:]]*$'; then
        printf 'check-compose-logging: %s: service %s declares no numeric max-file\n' \
            "$where" "$service" >&2
        failures=$((failures + 1))
        return
    fi
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

for file in "${files[@]}"; do
    if [ ! -f "$file" ]; then
        printf 'check-compose-logging: %s not found\n' "$file" >&2
        failures=$((failures + 1))
        continue
    fi

    # Split the file into one body file per service. Services live under
    # `services:` at two-space indentation; a block runs until the next
    # two-space key or the next top-level section.
    rm -f "$work"/svc.* "$work/order"
    awk -v out="$work" '
        /^services:[[:space:]]*$/ { in_services = 1; next }
        in_services && /^[^[:space:]#]/ { in_services = 0 }
        in_services && /^  [A-Za-z0-9_.-]+:[[:space:]]*$/ {
            name = $0
            sub(/^  /, "", name)
            sub(/:[[:space:]]*$/, "", name)
            target = out "/svc." name
            print name >> (out "/order")
            close(target)
            next
        }
        in_services && name != "" { print >> target }
    ' "$file"

    if [ ! -f "$work/order" ]; then
        printf 'check-compose-logging: %s declares no services\n' "$file" >&2
        failures=$((failures + 1))
        continue
    fi

    while IFS= read -r service; do
        [ -n "$service" ] || continue
        check_service "$file" "$service" "$work/svc.$service"
    done <"$work/order"
done

if [ "$checked" -eq 0 ]; then
    printf 'check-compose-logging: no services found in %s\n' "${files[*]}" >&2
    exit 1
fi

if [ "$failures" -gt 0 ]; then
    printf 'check-compose-logging: %d of %d services are unbounded\n' "$failures" "$checked" >&2
    exit 1
fi

printf 'check-compose-logging: %d services bounded (max-size + max-file)\n' "$checked"
exit 0
