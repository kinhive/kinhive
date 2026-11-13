#!/usr/bin/env bash
# scripts/tests/build-stamp.test.sh
#
# The build stamp is wired in three places and neither half fails on its own:
# dropping the Dockerfile `ARG`, its `ENV` export, or the CI `build-args` line
# all produce a binary that compiles fine and reports `dev` — silent, and only
# visible in a tester's report. This asserts all three, plus the compile-time
# read that consumes them.
#
#   bash scripts/tests/build-stamp.test.sh
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DOCKERFILE="$REPO_ROOT/packages/backend/Dockerfile"
CI="$REPO_ROOT/.github/workflows/ci.yml"
BUILD_INFO="$REPO_ROOT/packages/backend/src/build_info.rs"

failures=0
pass() { printf 'ok   %s\n' "$1"; }
fail() {
    printf 'FAIL %s: %s\n' "$1" "$2"
    failures=$((failures + 1))
}

# 1. The Dockerfile declares the build argument.
if grep -qE '^ARG KINHIVE_BUILD_SHA=' "$DOCKERFILE"; then
    pass "Dockerfile declares ARG KINHIVE_BUILD_SHA"
else
    fail "Dockerfile ARG" "no 'ARG KINHIVE_BUILD_SHA=' line in packages/backend/Dockerfile"
fi

# 2. The Dockerfile exports it, or `cargo build` never sees it.
if grep -qE '^ENV KINHIVE_BUILD_SHA=' "$DOCKERFILE"; then
    pass "Dockerfile exports ENV KINHIVE_BUILD_SHA"
else
    fail "Dockerfile ENV" "no 'ENV KINHIVE_BUILD_SHA=' line — an ARG alone is not in scope for cargo build"
fi

# 3. The ENV line must come before the final build, or it is a no-op for the
#    binary that ships. The final build starts at the `RUN touch` line that
#    re-touches the real sources (its `cargo build` is on the continuation).
arg_line=$(grep -nE '^ARG KINHIVE_BUILD_SHA=' "$DOCKERFILE" | cut -d: -f1 | head -n1)
env_line=$(grep -nE '^ENV KINHIVE_BUILD_SHA=' "$DOCKERFILE" | cut -d: -f1 | head -n1)
final_build=$(grep -nE '^RUN touch packages/protocol/src/lib\.rs' "$DOCKERFILE" | cut -d: -f1 | head -n1)
if [ -n "$arg_line" ] && [ -n "$env_line" ] && [ -n "$final_build" ] &&
    [ "$arg_line" -lt "$final_build" ] && [ "$env_line" -lt "$final_build" ]; then
    pass "ARG and ENV precede the final cargo build (lines $arg_line, $env_line < $final_build)"
else
    fail "Dockerfile ordering" \
        "ARG/ENV must precede the final build (arg=$arg_line env=$env_line build=$final_build)"
fi

# 4. CI passes the commit to the backend image build.
if grep -qE '^ *build-args: KINHIVE_BUILD_SHA=\$\{\{ github\.sha \}\}' "$CI"; then
    pass "CI passes KINHIVE_BUILD_SHA=\${{ github.sha }} as a build-arg"
else
    fail "CI build-args" "no 'build-args: KINHIVE_BUILD_SHA=\${{ github.sha }}' line in ci.yml"
fi

# 5. The build-arg belongs to the backend image step, not the web one: a stamp
#    on both is a stamp nobody reads.
backend_step=$(grep -n 'file: packages/backend/Dockerfile' "$CI" | cut -d: -f1 | head -n1)
build_arg_line=$(grep -nE '^ *build-args: KINHIVE_BUILD_SHA=' "$CI" | cut -d: -f1 | head -n1)
web_step=$(grep -n 'file: packages/web/Dockerfile' "$CI" | cut -d: -f1 | head -n1)
if [ -n "$backend_step" ] && [ -n "$build_arg_line" ] && [ -n "$web_step" ] &&
    [ "$build_arg_line" -gt "$backend_step" ] && [ "$build_arg_line" -lt "$web_step" ]; then
    pass "the build-arg sits on the backend image step"
else
    fail "CI build-arg placement" \
        "expected the build-arg between the backend step ($backend_step) and the web step ($web_step), got $build_arg_line"
fi

# 6. The binary reads the variable at compile time and falls back to `dev`.
if grep -qE 'option_env!\("KINHIVE_BUILD_SHA"\)' "$BUILD_INFO"; then
    pass "build_info reads KINHIVE_BUILD_SHA with option_env!"
else
    fail "compile-time read" 'no option_env!("KINHIVE_BUILD_SHA") in packages/backend/src/build_info.rs'
fi
if grep -qE 'pub const DEV_COMMIT: &str = "dev";' "$BUILD_INFO"; then
    pass "build_info reports \`dev\` for a build without the variable"
else
    fail "dev fallback" 'no `pub const DEV_COMMIT: &str = "dev";` in build_info.rs'
fi

echo
if [ "$failures" -gt 0 ]; then
    printf 'build-stamp: %d check(s) failed\n' "$failures"
    exit 1
fi
printf 'build-stamp: all checks passed\n'
