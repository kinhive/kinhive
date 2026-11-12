#!/usr/bin/env bash
# Exercise scripts/ci-changed-scopes.sh on a throwaway repository: one case per
# scope, the batch diff spanning several commits, and every fallback that has to
# widen the run.
#
#   bash scripts/tests/ci-changed-scopes.test.sh
set -euo pipefail

classifier="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/ci-changed-scopes.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

repo="$work/repo"
git init -q -b main "$repo"
git -C "$repo" config user.email ci@example.invalid
git -C "$repo" config user.name ci

commit() {
    local path
    for path in "$@"; do
        mkdir -p "$repo/$(dirname "$path")"
        printf '%s\n' "$path" >> "$repo/$path"
    done
    git -C "$repo" add -A
    git -C "$repo" commit -q -m "touch $*"
    git -C "$repo" rev-parse HEAD
}

root=$(commit docs/README.md)
docs_change=$(commit docs/notes.md)
workflow=$(commit .github/workflows/ci.yml)
tooling=$(commit scripts/tooling.sh)
openapi_shaper=$(commit scripts/generate-openapi-zod.mjs)
openapi_checker=$(commit scripts/check-openapi-generated.sh)
backend_change=$(commit packages/backend/src/lib.rs)
protocol_change=$(commit packages/protocol/src/lib.rs)
web_change=$(commit packages/web/src/app.mts)
compose=$(commit docker-compose.yml)
dockerfile=$(commit packages/web/Dockerfile)
rust_pin=$(commit Cargo.lock)
crate_toml=$(commit packages/backend/Cargo.toml)

git -C "$repo" checkout -q -b side "$root"
side=$(commit docs/side.md)
git -C "$repo" checkout -q main

expected() {
    printf 'backend=%s\nweb=%s\nruntime=%s\ngenerated=%s\nheavy=%s\nsuites=%s' \
        "$1" "$2" "$3" "$4" "$5" "$6"
}

no_suite=$(expected false false false false false '[]')
artifact_only=$(expected false false false true false '[]')
code_legs=$(expected true false false false true '["docker","integration","release-e2e"]')
crate_metadata=$(expected true false false true true '["docker","integration","release-e2e"]')
web_legs=$(expected false true false false true '["docker","integration","release-e2e"]')
code_and_web=$(expected true true false false true '["docker","integration","release-e2e"]')
docker_only=$(expected false false true false true '["docker"]')
everything=$(expected true true true true true '["docker","integration","release-e2e"]')

failures=0
check() {
    local name=$1 want=$2
    shift 2
    local got
    got=$(cd "$repo" && env "$@" bash "$classifier" 2> /dev/null)
    if [ "$got" = "$want" ]; then
        printf 'ok   %s\n' "$name"
    else
        printf 'FAIL %s\n  want: %s\n  got:  %s\n' "$name" "${want//$'\n'/ }" "${got//$'\n'/ }"
        failures=$((failures + 1))
    fi
}

check "docs only" "$no_suite" BASE="$root" HEAD="$docs_change"
check "workflow only" "$no_suite" BASE="$docs_change" HEAD="$workflow"
check "scripts only" "$no_suite" BASE="$workflow" HEAD="$tooling"
check "openapi shaper only" "$artifact_only" BASE="$tooling" HEAD="$openapi_shaper"
check "openapi checker only" "$artifact_only" BASE="$openapi_shaper" HEAD="$openapi_checker"
check "backend change" "$code_legs" BASE="$openapi_checker" HEAD="$backend_change"
check "protocol change" "$code_legs" BASE="$backend_change" HEAD="$protocol_change"
check "web change" "$web_legs" BASE="$protocol_change" HEAD="$web_change"
check "backend plus web" "$code_and_web" BASE="$openapi_checker" HEAD="$web_change"
check "whole batch" "$everything" BASE="$root" HEAD="$rust_pin"
check "compose only" "$docker_only" BASE="$web_change" HEAD="$compose"
check "dockerfile only" "$docker_only" BASE="$compose" HEAD="$dockerfile"
check "cargo lock" "$crate_metadata" BASE="$dockerfile" HEAD="$rust_pin"
check "crate metadata" "$crate_metadata" BASE="$rust_pin" HEAD="$crate_toml"
check "empty diff" "$no_suite" BASE="$rust_pin" HEAD="$rust_pin"
check "no base" "$everything" BASE="" HEAD="HEAD"
check "unknown base" "$everything" BASE="0000000000000000000000000000000000000000" HEAD="HEAD"
check "base off the branch" "$everything" BASE="$side" HEAD="$rust_pin"
check "full dispatch" "$everything" BASE="$docs_change" HEAD="$workflow" FULL=true

if [ "$failures" -gt 0 ]; then
    printf '\n%d case(s) failed\n' "$failures" >&2
    exit 1
fi
printf '\nall cases passed\n'
