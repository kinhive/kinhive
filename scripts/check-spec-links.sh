#!/usr/bin/env bash
# scripts/check-spec-links.sh
#
# Verify that backend test files contain Spec: annotations linking tests
# to living specifications, that every `specs/<f>.md § "<heading>"` reference
# resolves to a heading of that spec file, that every repo-relative file path
# named in a code span of specs/*.md exists (scripts/check-spec-paths.sh),
# then run the Story 68 companion scripts/check-spec-ids.sh (spec ID <-> test
# citation integrity). Exits 0 if all test files have at least one Spec:
# annotation, every section reference resolves, every spec path exists and the
# ID check is clean, non-zero otherwise.
#
# Usage: ./scripts/check-spec-links.sh [--strict] [--self-test]
#
# --strict: also check frontend test files (advisory by default)
# --self-test: prove the section-reference resolver on a fixture (good ref
#              resolves; an unresolvable heading and a wrapped reference are
#              both reported) and exit

set -euo pipefail

# Navigate to repo root
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

BACKEND_TESTS="packages/backend/tests"
PROTOCOL_TESTS="packages/protocol/tests"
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

# ── Protocol tests ────────────────────────────────────────────────────────────

if [ -d "$PROTOCOL_TESTS" ]; then
    echo ""
    echo "Protocol test files:"
    for f in "$PROTOCOL_TESTS"/*.rs; do
        [ -e "$f" ] || continue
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
fi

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

# ── Section reference resolution (Story 107) ─────────────────────────────────
# Every `specs/<f>.md § "<h>"` reference on the living surface (code, tests,
# specs, docs, scripts, infra, root README) must match a `## § <h>`, `## <h>`,
# `### <h>` or `#### <h>` heading of that spec file, and a reference must close
# on its own line — a wrapped reference resolves to nothing and is a finding.
# Planning artifacts (spdd/) may name sections that do not exist
# yet, so they are reported as advisory and never fail the gate.

collect_headings() {
    grep -E '^#{2,4} ' "$1" | sed -E 's/^#{2,4} +//' | sed -E 's/^§ +//' | sed -E 's/ +$//'
}

# resolve_section_refs <mode> <root> <file>... : mode is "gate" (exit-worthy) or
# "advisory". Prints one line per finding; sets SECTION_REF_FINDINGS.
SECTION_REF_FINDINGS=0
resolve_section_refs() {
    local mode="$1" root="$2"
    shift 2
    local refs kind loc file heading
    refs="$(awk '
        {
            line = $0
            while (match(line, /specs\/[A-Za-z0-9_.\/-]+\.md § "/)) {
                hit = substr(line, RSTART, RLENGTH)
                rest = substr(line, RSTART + RLENGTH)
                file = hit; sub(/ § "$/, "", file)
                q = index(rest, "\"")
                if (q == 0) {
                    print "WRAPPED\t" FILENAME ":" FNR "\t" file
                    break
                }
                print "REF\t" FILENAME ":" FNR "\t" file "\t" substr(rest, 1, q - 1)
                line = substr(rest, q + 1)
            }
        }' "$@")"
    SECTION_REF_FINDINGS=0
    while IFS=$'\t' read -r kind loc file heading; do
        [ -n "$kind" ] || continue
        local target="$root/$file"
        if [ "$kind" = "WRAPPED" ]; then
            echo "  ✗ $loc: § reference to $file is wrapped across lines"
            SECTION_REF_FINDINGS=$((SECTION_REF_FINDINGS + 1))
        elif [ ! -f "$target" ]; then
            echo "  ✗ $loc: $file not found"
            SECTION_REF_FINDINGS=$((SECTION_REF_FINDINGS + 1))
        elif ! collect_headings "$target" | grep -Fxq -- "$heading"; then
            echo "  ✗ $loc: $file § \"$heading\" matches no heading in that file"
            SECTION_REF_FINDINGS=$((SECTION_REF_FINDINGS + 1))
        fi
    done <<< "$refs"
}

run_self_test() {
    local tmp
    tmp="$(mktemp -d)"
    mkdir -p "$tmp/specs"
    cat > "$tmp/specs/demo.md" <<'FIXTURE'
# Spec: Demo

## § Real Heading

### Plain Heading
FIXTURE
    cat > "$tmp/probe.mts" <<'FIXTURE'
// Spec: specs/demo.md § "Real Heading"
// Spec: specs/demo.md § "Plain Heading"
// Spec: specs/demo.md § "Ghost Heading"
// Spec: specs/demo.md § "Wrapped
// Heading"
FIXTURE
    echo "=== Section Reference Self-Test (fixture: $tmp) ==="
    resolve_section_refs gate "$tmp" "$tmp/probe.mts"
    local got=$SECTION_REF_FINDINGS
    echo "  findings on the fixture: $got (expected 2: unresolvable heading + wrapped reference)"
    if [ "$got" -eq 2 ]; then
        echo "✓ self-test passed: unresolvable § headings fail, resolvable ones pass"
        echo "  (fixture left in $tmp; scratch entries idle 24h are pruned)"
        return 0
    fi
    echo "✗ self-test failed"
    return 1
}

for arg in "$@"; do
    if [ "$arg" = "--self-test" ]; then
        run_self_test
        exit $?
    fi
done

echo "Section references (living surface):"
# scripts/check-spec-links.sh is skipped: its embedded self-test fixture
# deliberately contains unresolvable references.
living_files="$(git ls-files | grep -E '^(packages|tests|specs|docs|scripts|infra)/|^README' | grep -Ev '\.(png|jpg|jpeg|svg|ico|woff2?|lock)$' | grep -v '^scripts/check-spec-links.sh$' | tr '\n' ' ')"
resolve_section_refs gate "." $living_files
if [ "$SECTION_REF_FINDINGS" -eq 0 ]; then
    echo "  ✓ every § reference resolves to a heading"
else
    EXIT_CODE=1
fi

echo ""
echo "Section references (planning artifacts, advisory):"
advisory_files="$(git ls-files 'spdd/*' | tr '\n' ' ')"
resolve_section_refs advisory "." $advisory_files
if [ "$SECTION_REF_FINDINGS" -gt 0 ]; then
    echo "  ⚠ $SECTION_REF_FINDINGS advisory reference(s) in spdd/ (planning artifacts naming sections not yet written; not gated)"
fi

# ── Spec path rot (Story 329) ─────────────────────────────────────────────────
# Every repo-relative file path named in a code span of specs/*.md must exist
# in the tree. A path legitimately absent (generated at build, supplied by a
# deployment) belongs in specs/path-allowlist.txt with a reason; globs and bare
# directories claim no single file and are advisory.

echo ""
if ! bash "$SCRIPT_DIR/check-spec-paths.sh"; then
    EXIT_CODE=1
fi

# ── Spec statement-ID check (Story 68) ────────────────────────────────────────
# Both directions of the binding: a spec ID with no citing Spec: annotation,
# a Spec: citation of an ID no spec defines, or a duplicate ID fails here.

echo ""
if ! bash "$SCRIPT_DIR/check-spec-ids.sh"; then
    EXIT_CODE=1
fi

# ── Invariant index (Story 500) ───────────────────────────────────────────────
# specs/invariants.md lists every statement the specs define, with the section
# that holds it and the tests that bind it. The definition set comes from
# check-spec-ids.sh, so the index cannot drift from the gate's own notion of a
# statement ID.

echo ""
if ! node "$SCRIPT_DIR/check-invariants.mjs"; then
    EXIT_CODE=1
fi

echo ""
if [ "$EXIT_CODE" -eq 0 ]; then
    echo "✓ Spec link audit passed: test links, section references, spec paths and statement IDs."
else
    echo "✗ Spec link audit failed (see the findings above)."
    echo "  Test links: add /// Spec: specs/<section>.md § \"<heading>\" before #[test]"
fi

exit "$EXIT_CODE"
