#!/usr/bin/env bash
# Verify scripts/hooks/secret-guard.sh across missing blocklists, CRLF/comment
# lines, staged blob detection, unstaged isolation, commit-message scanning and
# output redaction (Story 75 / #190 AC 4).
#
#   bash scripts/tests/secret-guard.test.sh
set -euo pipefail

guard="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/hooks/secret-guard.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

repo="$work/repo"
git init -q -b main "$repo"
git -C "$repo" config user.email test@example.invalid
git -C "$repo" config user.name test

patterns="$work/<blocklist>"
# Include comments, blank lines and CRLF endings to prove clean parsing.
printf '# test blocklist\r\n\r\nalpha-priv-node\r\n20999\r\npriv.internal.invalid\r\n' >"$patterns"

failures=0
pass() { printf 'ok   %s\n' "$1"; }
fail() {
  printf 'FAIL %s: %s\n' "$1" "$2"
  failures=$((failures + 1))
}

# 1. Missing blocklist exits 0 silently.
printf 'alpha-priv-node\n' >"$repo/doc.md"
git -C "$repo" add doc.md
if out=$(cd "$repo" && SENSITIVE_PATTERNS_FILE="$work/does-not-exist.txt" bash "$guard" --staged 2>&1); then
  if [ -z "$out" ]; then
    pass "missing blocklist skips silently"
  else
    fail "missing blocklist skips silently" "unexpected output: $out"
  fi
else
  fail "missing blocklist skips silently" "exited non-zero"
fi

# 2. Staged file carrying a real value fails and redacts the secret.
rc=0
out=$(cd "$repo" && SENSITIVE_PATTERNS_FILE="$patterns" bash "$guard" --staged 2>&1) || rc=$?
if [ "$rc" -ne 1 ]; then
  fail "staged secret blocked" "expected exit 1, got $rc"
elif [[ "$out" == *"alpha-priv-node"* ]]; then
  fail "staged secret blocked" "raw secret leaked into output: $out"
elif [[ "$out" != *"doc.md:1: <redacted>"* ]]; then
  fail "staged secret blocked" "expected redacted line reference, got: $out"
else
  pass "staged secret blocked and redacted"
fi

# 3. Placeholder values pass cleanly; unstaged working-tree scratch does not block.
printf 'host-a on port 20123 at example.com\n' >"$repo/doc.md"
git -C "$repo" add doc.md
printf 'scratch with 20999\n' >>"$repo/doc.md"
if out=$(cd "$repo" && SENSITIVE_PATTERNS_FILE="$patterns" bash "$guard" --staged 2>&1); then
  pass "clean index passes even when unstaged working tree holds a match"
else
  fail "clean index passes" "unexpected failure: $out"
fi
git -C "$repo" checkout -- doc.md

# 4. Commit message carrying a real domain fails and redacts; `#` comment lines are ignored.
msg_clean="$work/COMMIT_CLEAN"
printf 'docs: update host-a port notes\n# diff comment mentioning priv.internal.invalid\n' >"$msg_clean"
if out=$(cd "$repo" && SENSITIVE_PATTERNS_FILE="$patterns" bash "$guard" --commit-msg "$msg_clean" 2>&1); then
  pass "clean commit message ignores git comment lines"
else
  fail "clean commit message" "unexpected failure: $out"
fi

msg_leak="$work/COMMIT_LEAK"
printf 'chore: point relay at priv.internal.invalid\n' >"$msg_leak"
rc=0
out=$(cd "$repo" && SENSITIVE_PATTERNS_FILE="$patterns" bash "$guard" --commit-msg "$msg_leak" 2>&1) || rc=$?
if [ "$rc" -ne 1 ]; then
  fail "commit message leak blocked" "expected exit 1, got $rc"
elif [[ "$out" == *"priv.internal.invalid"* ]]; then
  fail "commit message leak blocked" "raw domain leaked into output: $out"
elif [[ "$out" != *"COMMIT_MSG:1: chore: point relay at <redacted>"* ]]; then
  fail "commit message leak blocked" "expected redacted commit message hit, got: $out"
else
  pass "commit message leak blocked and redacted"
fi

if [ "$failures" -gt 0 ]; then
  printf '%d test(s) failed\n' "$failures" >&2
  exit 1
fi
