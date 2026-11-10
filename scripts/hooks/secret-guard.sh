#!/usr/bin/env bash
# Block staged files and commit messages that contain any literal value from the
# out-of-git blocklist (SENSITIVE_PATTERNS_FILE, defaulting to
# <blocklist>).
#
# Exits 0 silently when the blocklist file is absent or has no active entries,
# so clones without private deployment metadata (CI runners, public contributors)
# never fail. Matched values are redacted in diagnostic output so terminal logs
# and transcripts never echo the blocked value.
#
# Usage:
#   secret-guard.sh --staged
#   secret-guard.sh --commit-msg <msg-file>
set -euo pipefail

PATTERNS_FILE=${SENSITIVE_PATTERNS_FILE:-"<blocklist>"}
REDACTED_TAG='<redacted>'
PATTERNS=()
CLEAN_PATTERNS_FILE=''

cleanup() {
  if [ -n "${CLEAN_PATTERNS_FILE:-}" ] && [ -f "$CLEAN_PATTERNS_FILE" ]; then
    rm -f -- "$CLEAN_PATTERNS_FILE"
  fi
}
trap cleanup EXIT

load_patterns() {
  [ -f "$PATTERNS_FILE" ] || return 1
  local line
  while IFS= read -r line || [ -n "$line" ]; do
    line=${line%$'\r'}
    case "$line" in
      '' | '#'*) continue ;;
    esac
    PATTERNS+=("$line")
  done <"$PATTERNS_FILE"
  [ "${#PATTERNS[@]}" -gt 0 ] || return 1

  CLEAN_PATTERNS_FILE=$(mktemp "${TMPDIR:-/tmp}/secret-guard-patterns.XXXXXX")
  chmod 600 "$CLEAN_PATTERNS_FILE"
  printf '%s\n' "${PATTERNS[@]}" >"$CLEAN_PATTERNS_FILE"
  return 0
}

redact() {
  local text=$1 value
  for value in "${PATTERNS[@]}"; do
    text=${text//"$value"/$REDACTED_TAG}
  done
  printf '%s' "$text"
}

check_staged() {
  load_patterns || return 0

  local -a staged=()
  local path
  while IFS= read -r -d '' path; do
    staged+=("$path")
  done < <(git diff --cached --name-only -z --diff-filter=ACMR)

  [ "${#staged[@]}" -gt 0 ] || return 0

  local raw
  raw=$(git grep --cached -n -I -F -f "$CLEAN_PATTERNS_FILE" -- "${staged[@]}" 2>/dev/null || true)
  [ -n "$raw" ] || return 0

  printf '[secret-guard] Blocked staged content matching %s:\n' "$PATTERNS_FILE" >&2
  local line
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    if [[ $line =~ ^(.*):([0-9]+):(.*)$ ]]; then
      printf '  %s:%s: %s\n' "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "$(redact "${BASH_REMATCH[3]}")" >&2
    else
      printf '  %s\n' "$(redact "$line")" >&2
    fi
  done <<<"$raw"
  return 1
}

check_commit_msg() {
  local msg_file=${1:-}
  if [ -z "$msg_file" ] || [ ! -f "$msg_file" ]; then
    printf '[secret-guard] usage: %s --commit-msg <msg-file>\n' "$0" >&2
    return 2
  fi

  load_patterns || return 0

  # Ignore comment lines added by `git commit -v` so unstaged diff context inside
  # COMMIT_EDITMSG comments does not trigger a false block.
  local stripped raw
  stripped=$(sed '/^#/d' "$msg_file")
  raw=$(printf '%s\n' "$stripped" | grep -n -F -f "$CLEAN_PATTERNS_FILE" 2>/dev/null || true)
  [ -n "$raw" ] || return 0

  printf '[secret-guard] Blocked commit message matching %s:\n' "$PATTERNS_FILE" >&2
  local line
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    if [[ $line =~ ^([0-9]+):(.*)$ ]]; then
      printf '  COMMIT_MSG:%s: %s\n' "${BASH_REMATCH[1]}" "$(redact "${BASH_REMATCH[2]}")" >&2
    else
      printf '  COMMIT_MSG: %s\n' "$(redact "$line")" >&2
    fi
  done <<<"$raw"
  return 1
}

case "${1:-}" in
  --staged)
    check_staged
    ;;
  --commit-msg)
    shift
    check_commit_msg "${1:-}"
    ;;
  *)
    printf 'usage: %s <--staged | --commit-msg <msg-file>>\n' "$0" >&2
    exit 2
    ;;
esac
