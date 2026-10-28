#!/bin/sh
# Count recorded advisory fires and judged-spurious fires over a commit range.
#
# Usage: scripts/advisory-fire-rate.sh [<git-log revision args>]
#   With no arguments, every commit reachable from HEAD is scanned.
#
# Records come from the Advisory-Fire: trailers the commit-msg gate appends
# (scripts/hooks/commitmsg-spdd-instruction-gate.sh). A record ending in
# "(judged-spurious)" was answered by the author with Behavior-Changed: no.
# The per-check false-positive rates are the measured evidence
# docs/spdd-guideline-audit-checklist.md ("When promoting an advisory check to
# blocking") requires before an advisory check may block.
set -eu

commits="$(git log --format='%H' "$@" | grep -c . || true)"

git log --format=%B "$@" | awk -v commits="$commits" '
  function rate(sp, n) {
    if (n == 0) return "n/a"
    return sprintf("%.1f%%", 100 * sp / n)
  }
  function report(c) {
    if (check_fires[c] > 0)
      printf "    %-5s %d fires, %d judged-spurious (%s)\n", c ":", check_fires[c], check_spurious[c] + 0, rate(check_spurious[c] + 0, check_fires[c])
  }
  /^Advisory-Fire: / {
    line = $0
    sub(/^Advisory-Fire: /, "", line)
    judged = 0
    if (line ~ / \(judged-spurious\)$/) {
      judged = 1
      sub(/ \(judged-spurious\)$/, "", line)
    }
    fires++
    if (judged) spurious++
    n = split(line, parts, /, */)
    for (i = 1; i <= n; i++) {
      check_fires[parts[i]]++
      if (judged) check_spurious[parts[i]]++
    }
  }
  END {
    printf "Advisory fire rate (%d commits scanned):\n\n", commits
    if (fires == 0) {
      print "  no Advisory-Fire: records in range"
      exit 0
    }
    printf "  fires:            %d\n", fires
    printf "  judged-spurious:  %d  (%s of fires)\n", spurious, rate(spurious, fires)
    print "  per check:"
    report("path")
    report("ast")
    for (c in check_fires)
      if (c != "path" && c != "ast") report(c)
  }
'
