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
SELF_TEST=0
EMIT_DEFS=0
for arg in "$@"; do
    case "$arg" in
        --strict) STRICT=1 ;;
        --self-test) SELF_TEST=1 ;;
        --emit-defs) EMIT_DEFS=1 ;;
        *) SPECS="$arg" ;;
    esac
done
# An ID token is PREFIX-NNN where PREFIX may contain hyphens (DOC-KEY-001);
# matched whole so a token is never split at an inner hyphen. ID_BODY is the
# same pattern without word boundaries or `{m,n}` intervals (mawk supports
# neither `\b` nor `{2,4}`).
ID_RE='\b[A-Z][A-Z0-9]*(-[A-Z0-9]+)*-[0-9]{2,4}\b'
ID_BODY='[A-Z][A-Z0-9]*(-[A-Z0-9]+)*-[0-9][0-9]([0-9]([0-9])?)?'
KEYWORD_RE='\b(MUST NOT|SHOULD NOT|MUST|SHOULD)\b'

# Emit one statement block per line as "<file>\t<line>\t<block>": consecutive
# non-empty lines that are not a fresh list item, heading or table row form a
# block, so a multi-line bullet / paragraph is one statement. Fenced code and
# code spans are dropped first. The line is the block's first line, which is
# where --emit-defs points the invariant index.
emit_blocks() {
    awk -v f="$1" '
        function flush() { if (buf != "") { print f "\t" start "\t" buf; buf = "" } }
        /^[[:space:]]*```/ { flush(); fence = !fence; next }
        fence { next }
        { gsub(/`[^`]*`/, "") }
        /^[[:space:]]*$/ { flush(); next }
        /^[[:space:]]*#/ { flush(); next }
        /^[[:space:]]*\|/ { flush(); print f "\t" FNR "\t" $0; next }
        /^[[:space:]]*([-*]|[0-9]+\.)[[:space:]]/ { flush(); buf = $0; start = FNR; next }
        { if (buf == "") start = FNR; buf = (buf == "" ? $0 : buf " " $0) }
        END { flush() }
    ' "$1"
}

blocks=""
for f in "$SPECS"/*.md; do
    [ -e "$f" ] || continue
    # Both files are indexes of citations, never a place a statement is
    # defined: conformance-audit.md is the audit procedure and findings log,
    # specs/invariants.md is the generated invariant index.
    [ "${f##*/}" = conformance-audit.md ] && continue
    [ "${f##*/}" = invariants.md ] && continue
    blocks+="$(emit_blocks "$f")"$'\n'
done

# Definitions, one per line: "<ID>\t<file>\t<not met 0|1>\t<line>".
defs="$(printf '%s' "$blocks" | awk '
    {
        i = index($0, "\t")
        if (i == 0) next
        file = substr($0, 1, i - 1); rest = substr($0, i + 1)
        j = index(rest, "\t")
        if (j == 0) next
        line = substr(rest, 1, j - 1); text = substr(rest, j + 1)
        notmet = (index(text, "**Not met:**") > 0)
        while (match(text, /\*\*[A-Z][A-Z0-9]*(-[A-Z0-9]+)*-[0-9][0-9]+/)) {
            print substr(text, RSTART + 2, RLENGTH - 2) "\t" file "\t" notmet "\t" line
            text = substr(text, RSTART + RLENGTH)
        }
    }')"

# Test citations, one per line: "<ID>\t<file:line>".
#
# One deterministic awk pass over `git grep -n` output: the location is parsed
# off the front of each `file:line:content` record and the IDs are scanned in
# the remainder, so an ID can never be paired with another line's location.
# `loc` is per-record state, reset by construction, so a `Spec:` citation that
# carries no ID contributes nothing instead of poisoning the next record.
#
# The ID scan reproduces `grep -oE '\b...\b'` (mawk has no \b): leftmost match,
# then the longest end position that still closes on a non-word character.
emit_refs() {
    awk -v body="$ID_BODY" '
        function wordchar(c) { return c ~ /^[A-Za-z0-9_]$/ }
        {
            if (!match($0, /^[^:]+:[0-9]+:/)) next
            loc = substr($0, 1, RLENGTH - 1)
            text = substr($0, RLENGTH + 1)
            n = length(text); pos = 1
            while (pos <= n) {
                tail = substr(text, pos)
                if (!match(tail, body)) break
                start = pos + RSTART - 1
                prev = (start > 1) ? substr(text, start - 1, 1) : ""
                if (prev != "" && wordchar(prev)) { pos = start + 1; continue }
                for (len = RLENGTH; len >= 1; len--) {
                    cand = substr(text, start, len)
                    if (cand !~ ("^" body "$")) continue
                    nextc = substr(text, start + len, 1)
                    if (nextc != "" && wordchar(nextc)) continue
                    print cand "\t" loc
                    pos = start + len
                    break
                }
                if (len < 1) pos = start + 1
            }
        }'
}
refs="$(git grep -n -E 'Spec:' -- packages tests 2>/dev/null | emit_refs)"

# Fixture coverage for the citation index. The gate's own failure mode was a
# ref paired with the wrong location and an ID matched mid-token, so the cases
# pin the pairing and the token boundaries, not just the ID set: two IDs on one
# citation, a citation with no ID ahead of one with an ID (the stale-loc
# poison), a path containing digits, and tokens that only a word-boundary-exact
# scan rejects.
#
# The spec paths are assembled from fragments: check-spec-links.sh scans every
# file under scripts/ for `specs/<f>.md § "<h>"` and would resolve a literal
# fixture path against the repo.
run_self_test() {
    local fixture expected got spec_a spec_b spec_c
    spec_a="specs/$(printf 'x').md"
    spec_b="specs/$(printf 'operator').md"
    spec_c="specs/$(printf 'ui-components').md"
    fixture="$(printf '%s\n' \
        "packages/web/src/client/__tests__/Layer2.test.mts:66:    /// Spec: $spec_a § \"H\" [NETVIEW-001] [AUTH-009]" \
        "packages/backend/src/a.rs:6://! Spec: $spec_b § \"Trust Boundary\"" \
        "packages/backend/src/a.rs:146:    /// Spec: $spec_b § \"Admin Token\" [OPAUTH-002]" \
        "packages/web/src/v2/__tests__/ui2.test.mts:31:    /// Spec: $spec_c § \"Cards\" [CARD-004]" \
        "packages/backend/src/b.rs:9:    /// Spec: $spec_b § \"Boundaries\" [AUTH-00199] [ABC-001-DEF-002_X]" \
        "no location prefix, so this record must contribute nothing [STRAY-001]")"
    expected="$(printf '%s\n' \
        $'NETVIEW-001	packages/web/src/client/__tests__/Layer2.test.mts:66' \
        $'AUTH-009	packages/web/src/client/__tests__/Layer2.test.mts:66' \
        $'OPAUTH-002	packages/backend/src/a.rs:146' \
        $'CARD-004	packages/web/src/v2/__tests__/ui2.test.mts:31' \
        $'ABC-001	packages/backend/src/b.rs:9')"
    got="$(printf '%s\n' "$fixture" | emit_refs)"

    echo "=== Citation Index Self-Test ==="
    if [ "$got" = "$expected" ]; then
        echo "  ✓ two IDs on one citation both keep its location"
        echo "  ✓ a citation with no ID does not poison the next citation's location"
        echo "  ✓ a path containing digits is parsed as the location, not as content"
        echo "  ✓ AUTH-00199 yields no ID and ABC-001-DEF-002_X yields ABC-001"
        echo "  ✓ a record with no file:line prefix contributes no ref"
        echo "✓ self-test passed: the citation index pairs every ID with its own file:line"
        return 0
    fi
    echo "  ✗ citation index does not match the expected pairing"
    echo "--- expected"
    printf '%s\n' "$expected"
    echo "--- got"
    printf '%s\n' "$got"
    printf '1 self-test case failed\n' >&2
    return 1
}

if [ "$SELF_TEST" = 1 ]; then
    run_self_test
    exit $?
fi

# Machine-readable definition set for scripts/check-invariants.mjs:
# "<ID>\t<file>\t<line>". One parser, two consumers — the invariant index must
# agree with what this gate calls a statement, not with a second convention.
if [ "$EMIT_DEFS" = 1 ]; then
    printf '%s\n' "$defs" | awk -F'\t' 'NF >= 4 { print $1 "\t" $2 "\t" $4 }'
    exit 0
fi

total=0
identified=0
declare -a unbound=()
while IFS=$'\t' read -r f _ block; do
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
# Cited-ID and defined-ID sets, built once. Membership is an associative-array
# lookup rather than `... | grep -qx`: under `set -o pipefail` a `grep -q` that
# exits on its first match SIGPIPEs the upstream stage, so the pipeline reports
# 141 and a cited ID reads as uncited. That is the gate's nondeterminism.
declare -A CITED=() DEFINED=()
while IFS= read -r id; do
    [ -n "$id" ] && CITED["$id"]=1
done < <(printf '%s\n' "$refs" | cut -f1)
while IFS= read -r id; do
    [ -n "$id" ] && DEFINED["$id"]=1
done < <(ids)

section "IDs no test cites (**Not met:** statements excluded):"
while IFS=$'\t' read -r id file nm _; do
    [ -n "$id" ] || continue
    if [ -n "${CITED[$id]:-}" ]; then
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
    [ -n "${DEFINED[$id]:-}" ] || gate_item "$id ($loc)"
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
