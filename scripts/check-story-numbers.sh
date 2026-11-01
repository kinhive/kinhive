#!/usr/bin/env bash
# scripts/check-story-numbers.sh
#
# Report user-story numbers claimed by more than one story file.
#
# A number is duplicated when the same `[User-story-N]` appears with two
# different filenames across the refs below — the case that merges cleanly and
# therefore lands unnoticed. Two refs holding the SAME file are normal: every
# branch inherits master's stories.
#
# Numbers are normally allocated through scripts/spdd-next-story.sh, which
# cannot collide; this is the backstop for cards created by hand or by a
# session that skipped the allocator.
#
# Scope: refs/remotes/origin/master plus the heads of OPEN pull requests, plus
# HEAD. Without `gh` (or unauthenticated), every remote branch is scanned
# instead. Refs sharing a commit are counted once.
#
# Usage: bash scripts/check-story-numbers.sh
# Exit 1 when a number is claimed twice; 0 otherwise.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

refs=()
declare -A seen_sha=()
add_ref() {
    local r="$1" sha
    sha="$(git rev-parse --verify --quiet "$r^{commit}" || true)"
    [ -n "$sha" ] || return 0
    [ -n "${seen_sha[$sha]:-}" ] && return 0
    seen_sha[$sha]=1
    refs+=("$r")
}

add_ref refs/remotes/origin/master

heads=""
if command -v gh >/dev/null 2>&1; then
    heads="$(gh pr list --state open --json headRefName --jq '.[].headRefName' 2>/dev/null || true)"
fi
if [ -z "$heads" ]; then
    heads="$(git for-each-ref --format='%(refname:short)' refs/remotes/origin | sed -n 's#^origin/##p' | grep -vx 'HEAD' || true)"
fi
for h in $heads; do
    add_ref "refs/remotes/origin/$h"
done
add_ref HEAD

pairs=""
for r in "${refs[@]}"; do
    while IFS= read -r path; do
        [ -n "$path" ] || continue
        name="${path##*/}"
        n="$(printf '%s\n' "$name" | sed -nE 's/^\[User-story-([0-9]+)\].*/\1/p')"
        [ -n "$n" ] || continue
        pairs+="$n"$'\t'"$name"$'\t'"$r"$'\n'
    done < <(git ls-tree -r --name-only "$r" -- requirements/)
done

dupes="$(printf '%s' "$pairs" | awk -F'\t' 'NF { key = $1 SUBSEP $2; if (!(key in seen)) { seen[key] = 1; names[$1] = names[$1] "\t" $2 } } END { for (n in names) { c = split(substr(names[n], 2), a, "\t"); if (c > 1) print n } }' | sort -n)"
[ -n "$dupes" ] || exit 0

for n in $dupes; do
    echo "[story-numbers] duplicate User Story $n is claimed by more than one file:" >&2
    printf '%s' "$pairs" | awk -F'\t' -v n="$n" '$1 == n { print "  " $2 "  (" $3 ")" }' | sort -u >&2
done
exit 1
