#!/usr/bin/env bash
# scripts/spdd-next-story.sh
#
# Allocate the next free user-story number, atomically.
#
# A number is claimed by creating refs/spdd/story-<N> on the remote. The push
# uses --force-with-lease=<ref>: (the ref must still be absent), so two parallel
# runs that compute the same N cannot both win: the loser is rejected and
# retries with N+1. Claims are never deleted — the refs are the number registry
# and are invisible in the branch list.
#
# Prints the claimed number on stdout; diagnostics go to stderr.
#
# Usage: bash scripts/spdd-next-story.sh [--remote <name>]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

REMOTE="${SPDD_REMOTE:-origin}"
NS="refs/spdd/story"
MAX_ATTEMPTS=50

while [ $# -gt 0 ]; do
    case "$1" in
        --remote) [ $# -gt 1 ] || { echo "--remote needs a value" >&2; exit 2; }; REMOTE="$2"; shift 2 ;;
        -h|--help) sed -n '2,14p' "$0"; exit 0 ;;
        *) echo "unknown argument $1" >&2; exit 2 ;;
    esac
done

max_num() { sort -n | sed '/^$/d' | tail -1; }

base="$(git rev-parse --verify --quiet "refs/remotes/$REMOTE/master" || true)"
if [ -z "$base" ]; then
    git fetch --quiet "$REMOTE" master
    base="$(git rev-parse --verify "refs/remotes/$REMOTE/master")"
fi

highest=0
from_claims="$(git ls-remote --refs "$REMOTE" "$NS/*" 2>/dev/null | sed -nE "s#.*$NS/([0-9]+)\$#\\1#p" | max_num)"
from_tree="$(git ls-tree -r --name-only "$base" -- requirements/ | sed -nE 's#.*\[User-story-([0-9]+)\].*#\1#p' | max_num)"
from_worktree="$(ls requirements/ 2>/dev/null | sed -nE 's/^\[User-story-([0-9]+)\].*/\1/p' | max_num)"
for v in "$from_claims" "$from_tree" "$from_worktree"; do
    [ -n "${v:-}" ] || continue
    if [ "$v" -gt "$highest" ]; then highest="$v"; fi
done

n=$((highest + 1))
attempt=1
while [ "$attempt" -le "$MAX_ATTEMPTS" ]; do
    # The claimed ref must point at a UNIQUE object: pushing the same commit
    # twice makes git answer "Everything up-to-date" without checking the
    # lease, which would let two claimants of the same N both succeed.
    claim_sha="$(printf 'spdd story %s reserved by pid %s %s\n' "$n" "$$" "$RANDOM$RANDOM" \
        | git commit-tree "$base^{tree}" -p "$base")"
    if out="$(git push --force-with-lease="$NS/$n:" "$REMOTE" "$claim_sha:$NS/$n" 2>&1)"; then
        echo "$n"
        exit 0
    fi
    case "$out" in
        *"stale info"*|*"already exists"*|*"non-fast-forward"*)
            n=$((n + 1))
            attempt=$((attempt + 1))
            ;;
        *)
            echo "spdd-next-story: push failed: $out" >&2
            exit 1
            ;;
    esac
done
echo "spdd-next-story: could not claim a number after $MAX_ATTEMPTS attempts" >&2
exit 1
