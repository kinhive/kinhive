#!/usr/bin/env bash
# Classify the paths a CI run changed into the suites that can be affected by
# them, so a default-branch batch provisions only the heavy work its diff can
# break. `generated` answers a narrower question for pull requests: whether the
# diff can change the committed OpenAPI artifacts.
#
# Writes `key=value` lines on stdout (a workflow step appends them to
# $GITHUB_OUTPUT) and diagnostics on stderr. An input the classifier cannot
# resolve falls back to every suite: a wrong "skip" hides a break, a wrong "run"
# only costs runner minutes.
#
# Environment:
#   BASE  commit to diff from; empty means unresolved
#   HEAD  commit to diff to (default HEAD)
#   FULL  "true" provisions every suite regardless of the diff
set -euo pipefail

base=${BASE:-}
head=${HEAD:-HEAD}
full=${FULL:-false}

backend=false
web=false
runtime=false
generated=false
count=0
matched=()

# Inputs of the container images and of the compose stack. This scope is what
# scripts/smoke-prod-images.sh exercises: it builds both `runtime` stages and
# boots the production pair, which is the only check that sees a production-only
# regression (a file the minimal image lacks, the entrypoint shape, the node path
# a healthcheck names).
touches_runtime() {
    case "$1" in
        docker-compose*.yml | compose-e2e.env | packages/*/Dockerfile | .dockerignore) return 0 ;;
    esac
    return 1
}

# Source trees and lockfiles the Rust workspace compiles.
touches_backend() {
    case "$1" in
        packages/backend/* | packages/protocol/* | Cargo.toml | Cargo.lock | rust-toolchain.toml | .cargo/*) return 0 ;;
    esac
    return 1
}

# Inputs of the committed OpenAPI artifacts that a pull request can prove
# without paying for a release compile of the backend: the crate metadata the
# serializer copies into `info`, the dependency resolution that decides the
# generator and formatter versions, the artifacts themselves, and the scripts
# that generate and check them. A source-only change is deliberately absent -
# it can stale the document too, but proving that on every backend pull request
# costs a cold release build (~9 minutes measured), while the default-branch
# batch already runs the same check for the price of its own compile.
touches_generated() {
    case "$1" in
        Cargo.toml | */Cargo.toml | Cargo.lock | rust-toolchain.toml) return 0 ;;
        packages/web/src/client/generated/* | scripts/generate-openapi*) return 0 ;;
        # The check's own implementation: a pull request that edits it has to
        # prove the check still passes on a current artifact.
        scripts/check-openapi-generated.sh | scripts/ci-changed-scopes.sh) return 0 ;;
        package.json | pnpm-lock.yaml | pnpm-workspace.yaml) return 0 ;;
    esac
    return 1
}

# Source trees, toolchain pins and configs the web bundle and the JS test
# runners read.
touches_web() {
    case "$1" in
        packages/web/* | tests/* | package.json | pnpm-lock.yaml | pnpm-workspace.yaml) return 0 ;;
        .npmrc | .nvmrc | turbo.json | tsconfig*.json | playwright.config.ts | vitest.config.mts) return 0 ;;
    esac
    return 1
}

set_every_scope() {
    echo "$1: every suite runs" >&2
    backend=true
    web=true
    runtime=true
    generated=true
}

if [ "$full" = "true" ]; then
    set_every_scope "full dispatch requested"
elif [ -z "$base" ]; then
    set_every_scope "no base commit to diff against"
elif ! git rev-parse --verify --quiet "${base}^{commit}" > /dev/null; then
    set_every_scope "base ${base} is not in this clone"
elif ! git merge-base --is-ancestor "$base" "$head"; then
    set_every_scope "base ${base} is not an ancestor of ${head}"
else
    while IFS= read -r -d '' path; do
        count=$((count + 1))
        # A container input cannot change what a test suite compiles, so it
        # stops here instead of widening the code scopes.
        if touches_runtime "$path"; then
            runtime=true
            matched+=("runtime  $path")
            continue
        fi
        if touches_backend "$path"; then
            backend=true
            matched+=("backend  $path")
        fi
        if touches_web "$path"; then
            web=true
            matched+=("web      $path")
        fi
        if touches_generated "$path"; then
            generated=true
            matched+=("generated  $path")
        fi
    done < <(git diff --name-only --no-renames -z "$base" "$head")

    if [ "${#matched[@]}" -gt 0 ]; then
        printf '%s\n' "${matched[@]}" >&2
    fi
fi

heavy=false
suites='[]'
# `docker-image-publish` promotes the `sha-` tag the docker leg pushes, so every
# non-empty suite set includes it. `integration` runs the Rust test binaries,
# `release-e2e` builds the release backend and runs the web and browser suites;
# both follow a backend or web change.
if [ "$backend" = true ] || [ "$web" = true ]; then
    heavy=true
    suites='["docker","integration","release-e2e"]'
elif [ "$runtime" = true ]; then
    heavy=true
    suites='["docker"]'
fi

echo "scopes: backend=${backend} web=${web} runtime=${runtime} generated=${generated} over ${count} changed file(s)" >&2

echo "backend=${backend}"
echo "web=${web}"
echo "runtime=${runtime}"
echo "generated=${generated}"
echo "heavy=${heavy}"
echo "suites=${suites}"
