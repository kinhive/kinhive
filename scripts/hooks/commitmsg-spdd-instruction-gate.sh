#!/bin/sh
set -eu

msg_file="$1"
msg="$(cat "$msg_file")"

# Skip auto-generated or merge commits.
if printf '%s\n' "$msg" | grep -qE '^(Merge |fixup!|squash!)'; then
  exit 0
fi

if ! printf '%s\n' "$msg" | grep -qE '^SPDD: (full|lightweight)$'; then
  echo "[commit-msg-gate] Missing line: SPDD: full|lightweight"
  exit 1
fi

if ! printf '%s\n' "$msg" | grep -qE '^Instructions-Read: .+'; then
  echo "[commit-msg-gate] Missing line: Instructions-Read: <file1,file2,...>"
  exit 1
fi

mode="$(printf '%s\n' "$msg" | sed -nE 's/^SPDD: (full|lightweight)$/\1/p' | head -n1)"
staged_files="$(git diff --cached --name-only --diff-filter=ACMR)"

if [ "$mode" = "full" ]; then
  if ! printf '%s\n' "$staged_files" | grep -qE '^(requirements/|spdd/(analysis|prompt)/)'; then
    echo "[commit-msg-gate] SPDD: full requires staged artifacts in requirements/ or spdd/analysis/ or spdd/prompt/."
    exit 1
  fi
fi

if [ "$mode" = "lightweight" ]; then
  if ! printf '%s\n' "$msg" | grep -qE '^SPDD-Reason: .+'; then
    echo "[commit-msg-gate] SPDD: lightweight requires line: SPDD-Reason: <why full flow skipped>."
    exit 1
  fi
fi

# --- Optional advisory trailers (warn, don't block) ---

# SPDD-Prompt: path — validate referenced file exists on disk
spdd_prompt="$(printf '%s\n' "$msg" | sed -nE 's/^SPDD-Prompt: (.+)$/\1/p' | head -n1)"
if [ -n "$spdd_prompt" ] && [ ! -f "$spdd_prompt" ]; then
  echo "[commit-msg-gate] WARNING: SPDD-Prompt references '$spdd_prompt' which does not exist on disk."
fi

# Behavior-Changed: yes — advise if specs/ not staged
behavior_changed="$(printf '%s\n' "$msg" | sed -nE 's/^Behavior-Changed: (.+)$/\1/p' | head -n1)"
if [ "$behavior_changed" = "yes" ]; then
  if ! printf '%s\n' "$staged_files" | grep -qE '^specs/'; then
    echo "[commit-msg-gate] WARNING: Behavior-Changed: yes but no specs/ file staged. Consider updating specs/."
  fi
fi

exit 0
