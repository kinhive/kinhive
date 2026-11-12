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

if [ "$mode" = "lightweight" ]; then
  if ! printf '%s\n' "$msg" | grep -qE '^SPDD-Reason: .+'; then
    echo "[commit-msg-gate] SPDD: lightweight requires line: SPDD-Reason: <why full flow skipped>."
    exit 1
  fi
fi

# --- Story reference ---------------------------------------------------------
# Story cards are GitHub issues. A source/test change is covered by a
# `Story: #<n>` line naming the issue it implements, by staged planning
# artifacts, or by a lightweight waiver entry.

touches_code=0
if printf '%s\n' "$staged_files" | grep -qE '^(packages/(backend|protocol|web)/src/|packages/(backend|protocol)/tests/|tests/e2e/)'; then
  touches_code=1
fi

has_story_ref=0
if printf '%s\n' "$msg" | grep -qE '^Story: #[0-9]+$'; then
  has_story_ref=1
fi

has_planning=0
if printf '%s\n' "$staged_files" | grep -qE '^spdd/(analysis|prompt)/'; then
  has_planning=1
fi

has_waiver=0
if printf '%s\n' "$staged_files" | grep -qE '^spdd/review/waivers/[^/]+\.md$'; then
  has_waiver=1
fi

if [ "$touches_code" = 1 ]; then
  if [ "$mode" = "full" ]; then
    if [ "$has_story_ref" = 0 ] && [ "$has_planning" = 0 ]; then
      echo "[commit-msg-gate] SPDD: full on source/test changes requires a Story: #<issue> line or staged spdd/analysis|prompt artifacts."
      exit 1
    fi
  elif [ "$has_waiver" = 0 ] && [ "$has_story_ref" = 0 ]; then
    echo "[commit-msg-gate] SPDD: lightweight on source/test changes requires a staged waiver entry (spdd/review/waivers/<date>-<slug>.md) or a Story: #<issue> line."
    exit 1
  fi
fi

# --- Optional advisory trailers (warn, don't block) ---

# SPDD-Prompt: path — validate referenced file exists on disk
spdd_prompt="$(printf '%s\n' "$msg" | sed -nE 's/^SPDD-Prompt: (.+)$/\1/p' | head -n1)"
if [ -n "$spdd_prompt" ] && [ ! -f "$spdd_prompt" ]; then
  echo "[commit-msg-gate] WARNING: SPDD-Prompt references '$spdd_prompt' which does not exist on disk."
fi

# Behavior-Changed: yes|no — the author's judgment for this commit.
# yes = behavior changed (specs/ should carry it); no = any advisory lint fire
# on this commit is judged spurious.
behavior_changed="$(printf '%s\n' "$msg" | sed -nE 's/^Behavior-Changed: (.+)$/\1/p' | head -n1)"
if [ -n "$behavior_changed" ] && [ "$behavior_changed" != "yes" ] && [ "$behavior_changed" != "no" ]; then
  echo "[commit-msg-gate] WARNING: Behavior-Changed: '$behavior_changed' is neither yes nor no."
fi
if [ "$behavior_changed" = "yes" ]; then
  if ! printf '%s\n' "$staged_files" | grep -qE '^specs/'; then
    echo "[commit-msg-gate] WARNING: Behavior-Changed: yes but no specs/ file staged. Consider updating specs/."
  fi
fi

# --- Owning spec pointer ------------------------------------------------
# Derived on every run from path mentions in specs/ and Spec: citations in the
# staged files. Names at most three owners, stays silent when none resolves,
# and never changes the exit code.

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
if command -v node >/dev/null 2>&1; then
  node "$SCRIPT_DIR/../spec-owner.mjs" --staged 2>/dev/null || true
fi

# --- Advisory behavior lint ---
# Detection runs here rather than in pre-commit so a single warning can be
# answered by the Behavior-Changed: trailer. Every fire is recorded as an
# Advisory-Fire: trailer that scripts/advisory-fire-rate.sh counts.
if printf '%s\n' "$msg" | grep -qE '^Advisory-Fire: '; then
  exit 0
fi

checks=""

# Path heuristic: behavior signals in staged source diffs (new handler routes,
# error status codes) or staged Cedar policy files. Scanned only in
# packages/*/src/ and *.cedar — docs and tooling changes never fire.
if ! printf '%s\n' "$staged_files" | grep -qE '^specs/'; then
  behavior_signals=0
  source_diff="$(git diff --cached -U0 -- 'packages/backend/src/' 'packages/protocol/src/' 'packages/web/src/')"
  if printf '%s\n' "$source_diff" | grep -qE '^\+.*(\.route\(|\.get\(|\.post\(|\.put\(|\.delete\()'; then
    behavior_signals=$((behavior_signals + 1))
  fi
  if printf '%s\n' "$source_diff" | grep -qE '^\+.*StatusCode::(FORBIDDEN|UNAUTHORIZED|NOT_FOUND|CONFLICT)'; then
    behavior_signals=$((behavior_signals + 1))
  fi
  if printf '%s\n' "$staged_files" | grep -qE '\.cedar$'; then
    behavior_signals=$((behavior_signals + 1))
  fi
  if [ "$behavior_signals" -gt 0 ]; then
    checks="path"
  fi
fi

# AST structural-change detection (tree-sitter); silent when clean and when
# specs/ is staged
ast_findings=""
if command -v node >/dev/null 2>&1; then
  ast_out="$(node "$SCRIPT_DIR/advisory-spdd-lint-ast.mjs" --staged 2>/dev/null || true)"
  if [ -n "$ast_out" ]; then
    checks="${checks:+$checks, }ast"
    ast_findings="$(printf '%s\n' "$ast_out" | grep -v '^  Consider ' || true)"
  fi
fi

if [ -n "$checks" ]; then
  judgment=""
  if [ "$behavior_changed" = "no" ]; then
    judgment=" (judged-spurious)"
  fi
  printf '\nAdvisory-Fire: %s%s\n' "$checks" "$judgment" >>"$msg_file"
  if [ "$behavior_changed" = "no" ]; then
    echo "[commit-msg-gate] Advisory behavior lint fired ($checks); recorded as judged-spurious (Behavior-Changed: no)."
  elif [ "$behavior_changed" = "yes" ]; then
    echo "[commit-msg-gate] Advisory behavior lint fired ($checks); recorded as a kept fire (Behavior-Changed: yes)."
  else
    echo "[commit-msg-gate] WARNING: advisory behavior lint fired ($checks) and no Behavior-Changed: trailer answers it."
    echo "  Add Behavior-Changed: yes (behavior changed; update specs/) or no (judged spurious)."
  fi
  if [ -n "$ast_findings" ]; then
    printf '%s\n' "$ast_findings"
  fi
fi

exit 0
