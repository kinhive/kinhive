#!/usr/bin/env bash
# scripts/check-spec-ids.sh
#
# Story 68 ID-coverage audit (audit-only). Reports which normative spec
# statements carry a stable ID and which do not. Always exits 0 — it is a
# report, not a gate. Story 68 step 6 flips it to hard-gate enforcement only
# after the audited statement set is clean and the maintainer approves.
#
# A "normative statement" is a block (paragraph or list item) carrying an RFC
# keyword (MUST / SHOULD / MUST NOT / SHOULD NOT). A statement is "ID'd" when
# its block carries a stable ID token (e.g. AUTH-001, SPACE-003, WEBPROXY-002).
# Block-based so a multi-line statement whose ID sits on its first line is not
# miscounted.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

SPECS=${1:-specs}
ID_RE='\b[A-Z][A-Z0-9]{1,12}-[0-9]{2,4}\b'
KEYWORD_RE='\b(MUST NOT|SHOULD NOT|MUST|SHOULD)\b'

total=0
identified=0
declare -a unbound=()

# Emit one statement block per line: consecutive non-empty lines that are not a
# fresh list item form a block, so a multi-line bullet / paragraph is one
# statement.
emit_blocks() {
    awk '
        /^[[:space:]]*$/ { flush(); next }
        /^[[:space:]]*([-*]|[0-9]+\.)[[:space:]]/ { flush(); buf=$0; next }
        { if (buf=="") buf=$0; else buf=buf" "$0 }
        END { flush() }
        function flush() { if (buf!="") { print buf; buf="" } }
    ' "$1"
}

echo "=== Spec Statement ID Coverage (audit-only) ==="
echo ""

for f in "$SPECS"/*.md; do
    [ -e "$f" ] || continue
    while IFS= read -r block; do
        if grep -qE "$KEYWORD_RE" <<<"$block"; then
            total=$((total + 1))
            if grep -qE "$ID_RE" <<<"$block"; then
                identified=$((identified + 1))
            else
                unbound+=("$f: $block")
            fi
        fi
    done < <(emit_blocks "$f")
done

echo "Normative statements (MUST/SHOULD): $total"
echo "  with a stable ID:                 $identified"
echo "  without an ID (audit target):     ${#unbound[@]}"
echo ""

if [ "${#unbound[@]}" -gt 0 ]; then
    echo "Statements still needing IDs:"
    for u in "${unbound[@]}"; do
        echo "  - $u"
    done
fi

echo ""
echo "(audit-only: always exits 0 — not yet a gate)"
exit 0
