#!/usr/bin/env bash
# scripts/check-spec-links.sh
#
# Verify that backend test files contain Spec: annotations linking tests
# to living specifications, then run scripts/check-spec-links.sh's Story 68
# companion scripts/check-spec-ids.sh (spec ID <-> test citation integrity).
# Exits 0 if all test files have at least one Spec: annotation and the ID
# check is clean, non-zero otherwise.
#
# Usage: ./scripts/check-spec-links.sh [--strict]
#
# --strict: also check frontend test files (advisory by default)

set -euo pipefail

# Navigate to repo root
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

BACKEND_TESTS="packages/backend/tests"
WEB_TESTS="packages/web/src"
STRICT="${1:-}"
EXIT_CODE=0

echo "=== Spec Link Audit ==="
echo ""

# ── Backend tests ─────────────────────────────────────────────────────────────

echo "Backend test files:"
for f in "$BACKEND_TESTS"/*.rs; do
    # Skip helper modules
    base=$(basename "$f")
    if [[ "$base" == "support.rs" ]]; then
        continue
    fi

    if grep -q 'Spec:' "$f" 2>/dev/null; then
        count=$(grep -c 'Spec:' "$f")
        echo "  ✓ $f ($count links)"
    else
        echo "  ✗ $f (MISSING spec link)"
        EXIT_CODE=1
    fi
done

# ── Frontend tests (advisory unless --strict) ────────────────────────────────

echo ""
echo "Frontend test files ($([ "$STRICT" = "--strict" ] && echo "enforced" || echo "advisory")):"
missing_fe=0
for f in $(find "$WEB_TESTS" -name '*.test.mts' -o -name '*.test.ts' 2>/dev/null); do
    if ! grep -q 'Spec:' "$f" 2>/dev/null; then
        echo "  ⚠ $f (no spec link)"
        missing_fe=$((missing_fe + 1))
    fi
done

if [ "$missing_fe" -eq 0 ]; then
    echo "  ✓ All frontend tests have spec links"
elif [ "$STRICT" = "--strict" ]; then
    EXIT_CODE=1
fi

# ── Spec statement-ID check (Story 68) ────────────────────────────────────────
# Both directions of the binding: a spec ID with no citing Spec: annotation,
# a Spec: citation of an ID no spec defines, or a duplicate ID fails here.

echo ""
if ! bash "$SCRIPT_DIR/check-spec-ids.sh"; then
    EXIT_CODE=1
fi

echo ""
if [ "$EXIT_CODE" -eq 0 ]; then
    echo "✓ All required spec links present."
else
    echo "✗ Some test files are missing spec links."
    echo "  Add /// Spec: specs/<section>.md § \"<heading>\" before #[test]"
fi

exit "$EXIT_CODE"
