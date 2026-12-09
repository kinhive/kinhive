#!/usr/bin/env bash
# Proves scripts/check-docs-parity.mjs fails on both classes of drift it guards:
# a numbered docs page missing from one README map, and a translated pair whose
# heading shape no longer matches.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CHECK="$REPO_ROOT/scripts/check-docs-parity.mjs"
clean=""
drift=""
shape=""
trap 'rm -rf "$clean" "$drift" "$shape"' EXIT

make_fixture() {
    local dir
    dir="$(mktemp -d)"
    mkdir -p "$dir/scripts" "$dir/docs"
    cp "$CHECK" "$dir/scripts/"
    cp "$REPO_ROOT/README.md" "$REPO_ROOT/README.pl.md" "$dir/"
    cp "$REPO_ROOT"/docs/*.md "$dir/docs/"
    printf '%s\n' "$dir"
}

expect_fail() {
    local dir="$1" needle="$2" output
    if output="$(node "$dir/scripts/check-docs-parity.mjs" 2>&1)"; then
        echo "expected failure, got success:" >&2
        echo "$output" >&2
        exit 1
    fi
    case "$output" in
        *"$needle"*) ;;
        *)
            echo "expected '$needle' in the failure output, got:" >&2
            echo "$output" >&2
            exit 1
            ;;
    esac
}

clean="$(make_fixture)"
node "$clean/scripts/check-docs-parity.mjs" >/dev/null

drift="$(make_fixture)"
sed -i '/^- `docs\/13-logging-and-diagnostics.md`/d' "$drift/README.pl.md"
expect_fail "$drift" "README.pl.md: documentation map is missing docs/13-logging-and-diagnostics.md"

shape="$(make_fixture)"
sed -i '0,/^### /{/^### /d}' "$shape/docs/12-joiner-quickstart.pl.md"
expect_fail "$shape" "headings diverge"

echo "docs-parity.test.sh: OK"
