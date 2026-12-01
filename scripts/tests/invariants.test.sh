#!/usr/bin/env bash
# scripts/tests/invariants.test.sh
#
# The invariant index is only as good as the gate behind it, and the gate is
# only proven by failing: a check that never fails reads exactly like a check
# that passes. This runs the negative cases committed inside
# scripts/check-invariants.mjs, each against a fixture tree:
#
#   - a complete index passes (no false positive)
#   - a new invariant with no index row fails
#   - a row whose section link does not resolve fails
#   - a row naming a test that does not exist fails
#   - a row with no `<!-- invariant: ID -->` marker fails
#   - a protocol test's citation is credited to its test fn, and a helper `fn`
#     sitting next to it is never credited
#   - a file-header citation covers every test in its file
#   - a citation on one test binds only that test
#   - a citation attached to a helper `fn`, or a header citation in a file with
#     no test, is reported
#   - a bound-test clause nested under its statement stays out of the row
#
#   bash scripts/tests/invariants.test.sh
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

if ! command -v node >/dev/null 2>&1; then
    printf 'FAIL invariant index: node is not on PATH\n' >&2
    exit 1
fi

if node "$REPO_ROOT/scripts/check-invariants.mjs" --self-test; then
    printf 'ok   invariant index: both failure modes and both positive cases hold\n'
    exit 0
fi

printf 'FAIL invariant index: the self-test cases did not hold (see above)\n' >&2
exit 1
