#!/usr/bin/env bash
# scripts/check-spec-ids.sh [--strict] [specs-dir]
#
# Story 68 statement-ID audit of the living specs (conventions:
# docs/spdd-workflow-reference.md § "Living Spec Conventions"). Reports:
#   - normative statements (MUST / SHOULD / MUST NOT / SHOULD NOT) without an ID
#   - IDs defined more than once, and ID prefixes used in more than one spec file
#   - IDs no test cites, apart from statements marked **Not met:**
#   - test citations of IDs that no spec defines
#
# A "normative statement" is a block (paragraph, list item or table row)
# carrying an RFC keyword in capitals; fenced code and `code spans` are
# ignored. A statement is "ID'd" when its block carries a stable ID token
# (e.g. AUTH-001, SPACE-003, WEBPROXY-002, DOC-KEY-005). An ID is defined where
# a bold span starts with it (`**AUTH-001.**`, `**WEBHOST-001 (MUST).**`) and
# cited by any ID token on a `Spec:` comment line under packages/ or tests/
# (e.g. `/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-001]`).
# specs/conformance-audit.md is the audit procedure and findings log, not a
# behavior spec, so it is not scanned.
#
# ID integrity is a hard gate: duplicate IDs, IDs no test cites and citations
# of IDs no spec defines exit 1 by default. Unnumbered statements and prefixes
# shared between spec files stay report-only (the Story 68 audit set) until
# step 6 flips them to the hard gate; --strict exits 1 on any finding.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT" || exit 1

STRICT=0
SPECS=specs
for arg in "$@"; do
    case "$arg" in
        --strict) STRICT=1 ;;
        *) SPECS="$arg" ;;
    esac
done
# An ID token is PREFIX-NNN where PREFIX may contain hyphens (DOC-KEY-001);
# matched whole so a token is never split at an inner hyphen.
ID_RE='\b[A-Z][A-Z0-9]*(-[A-Z0-9]+)*-[0-9]{2,4}\b'
KEYWORD_RE='\b(MUST NOT|SHOULD NOT|MUST|SHOULD)\b'

# Emit one statement block per line as "<file>\t<block>": consecutive
# non-empty lines that are not a fresh list item, heading or table row form a
# block, so a multi-line bullet / paragraph is one statement. Fenced code and
# code spans are dropped first.
emit_blocks() {
    awk -v f="$1" '
        function flush() { if (buf != "") { print f "\t" buf; buf = "" } }
        /^[[:space:]]*```/ { flush(); fence = !fence; next }
        fence { next }
        { gsub(/`[^`]*`/, "") }
        /^[[:space:]]*$/ { flush(); next }
        /^[[:space:]]*#/ { flush(); next }
        /^[[:space:]]*\|/ { flush(); print f "\t" $0; next }
        /^[[:space:]]*([-*]|[0-9]+\.)[[:space:]]/ { flush(); buf = $0; next }
        { buf = (buf == "" ? $0 : buf " " $0) }
        END { flush() }
    ' "$1"
}

blocks=""
for f in "$SPECS"/*.md; do
    [ -e "$f" ] || continue
    [ "${f##*/}" = conformance-audit.md ] && continue
    blocks+="$(emit_blocks "$f")"$'\n'
done

# Definitions, one per line: "<ID>\t<file>\t<not met 0|1>".
defs="$(printf '%s' "$blocks" | awk '
    (i = index($0, "\t")) > 0 {
        file = substr($0, 1, i - 1); line = substr($0, i + 1)
        notmet = (index(line, "**Not met:**") > 0)
        while (match(line, /\*\*[A-Z][A-Z0-9]*(-[A-Z0-9]+)*-[0-9][0-9]+/)) {
            print substr(line, RSTART + 2, RLENGTH - 2) "\t" file "\t" notmet
            line = substr(line, RSTART + RLENGTH)
        }
    }')"

# Test citations, one per line: "<ID>\t<file:line>".
refs="$(git grep -n -E 'Spec:' -- packages tests 2>/dev/null | grep -oE "^[^:]+:[0-9]+:|$ID_RE" | awk '
    /:$/ { loc = substr($0, 1, length($0) - 1); next }
    { print $0 "\t" loc }')"

total=0
identified=0
declare -a unbound=()
while IFS=$'\t' read -r f block; do
    [ -n "$f" ] || continue
    if grep -qE "$KEYWORD_RE" <<<"$block"; then
        total=$((total + 1))
        if grep -qE "$ID_RE" <<<"$block"; then
            identified=$((identified + 1))
        else
            unbound+=("$f: $block")
        fi
    fi
done <<<"$blocks"

problems=0
fatal=0
section() { printf '\n%s\n' "$1"; }
item() { printf '  - %s\n' "$1"; problems=$((problems + 1)); }
gate_item() { item "$1"; fatal=$((fatal + 1)); }
ids() { printf '%s\n' "$defs" | cut -f1 | grep .; }

echo "=== Spec Statement ID Coverage (Story 68) ==="
echo ""
echo "Normative statements (MUST/SHOULD): $total"
echo "  with a stable ID:                 $identified"
echo "  without an ID (audit target):     ${#unbound[@]}"

if [ "${#unbound[@]}" -gt 0 ]; then
    problems=$((problems + ${#unbound[@]}))
    echo ""
    echo "Statements still needing IDs:"
    for u in "${unbound[@]}"; do
        echo "  - $u"
    done
fi

section "IDs defined more than once:"
while read -r id; do
    [ -n "$id" ] && gate_item "$id"
done < <(ids | sort | uniq -d)

section "ID prefixes used in more than one spec file:"
while read -r prefix; do
    [ -n "$prefix" ] || continue
    item "$prefix: $(printf '%s\n' "$defs" | awk -F'\t' -v p="$prefix" 'index($1, p "-") == 1 { print $2 }' | sort -u | tr '\n' ' ')"
done < <(printf '%s\n' "$defs" | awk -F'\t' 'NF { sub(/-[0-9]+$/, "", $1); print $1 "\t" $2 }' | sort -u | cut -f1 | uniq -d)

cited=0
notmet=0
section "IDs no test cites (**Not met:** statements excluded):"
while IFS=$'\t' read -r id file nm; do
    [ -n "$id" ] || continue
    if printf '%s\n' "$refs" | cut -f1 | grep -qx "$id"; then
        cited=$((cited + 1))
    elif [ "$nm" = 1 ]; then
        notmet=$((notmet + 1))
    else
        gate_item "$id ($file)"
    fi
done < <(printf '%s\n' "$defs" | awk '!seen[$0]++')

section "Test citations of IDs no spec defines:"
while IFS=$'\t' read -r id loc; do
    [ -n "$id" ] || continue
    ids | grep -qx "$id" || gate_item "$id ($loc)"
done <<<"$refs"

echo ""
echo "$(ids | wc -l | tr -d ' ') IDs: $cited cited by tests, $notmet not met, $problems finding(s) above."
echo ""
if [ "$STRICT" = 1 ]; then
    if [ "$problems" -eq 0 ]; then
        echo "(strict: no findings)"
        exit 0
    fi
    echo "(strict: exiting 1 on any finding — the Story 68 step 6 hard gate)"
    exit 1
fi
if [ "$fatal" -gt 0 ]; then
    echo "ID integrity gate: $fatal finding(s) (duplicate, uncited or dangling IDs) — exiting 1."
    exit 1
fi
echo "(ID integrity clean; unnumbered statements and shared prefixes stay report-only until step 6)"
exit 0
