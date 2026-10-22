#!/bin/sh
# Advisory SPDD lint — warns about potential workflow gaps.
# Always enabled. Non-blocking: always exits 0.
#
# Checks:
# 1. Behavior-likely changes (new routes, changed validation) without specs/ staged
# 2. Lightweight classification touching high-risk domains (only when commit msg available)
set -eu

# --- SPDD archive nudge (advisory, never blocks) ---
bash scripts/spdd-archive.sh check --quiet || true

staged_files="$(git diff --cached --name-only --diff-filter=ACMR)"
diff_content="$(git diff --cached -U0)"

# --- Check 1: Likely behavior change without specs/ update ---
has_specs_update="$(printf '%s\n' "$staged_files" | grep -c '^specs/' || true)"

# Heuristics for behavior change: new handler routes, error message changes, Cedar policy changes
behavior_signals=0
if printf '%s\n' "$diff_content" | grep -qE '^\+.*(\.route\(|\.get\(|\.post\(|\.put\(|\.delete\()'; then
  behavior_signals=$((behavior_signals + 1))
fi
if printf '%s\n' "$diff_content" | grep -qE '^\+.*StatusCode::(FORBIDDEN|UNAUTHORIZED|NOT_FOUND|CONFLICT)'; then
  behavior_signals=$((behavior_signals + 1))
fi
if printf '%s\n' "$staged_files" | grep -qE '\.cedar$'; then
  behavior_signals=$((behavior_signals + 1))
fi

if [ "$behavior_signals" -gt 0 ] && [ "$has_specs_update" -eq 0 ]; then
  echo "[advisory-spdd-lint] Detected likely behavior change ($behavior_signals signal(s)) but no specs/ file staged."
  echo "  Consider updating the relevant spec in specs/ or adding Behavior-Changed: yes trailer."
fi

# --- Check 2: Lightweight on high-risk paths ---
# Read commit message from .git/COMMIT_EDITMSG if available
commit_msg_file=".git/COMMIT_EDITMSG"
if [ -f "$commit_msg_file" ]; then
  mode="$(sed -nE 's/^SPDD: (full|lightweight)$/\1/p' "$commit_msg_file" | head -n1)"
  if [ "$mode" = "lightweight" ]; then
    high_risk_paths="sync|auth|entitlement|cedar|ticket|permission"
    if printf '%s\n' "$staged_files" | grep -qE "($high_risk_paths)"; then
      echo "[advisory-spdd-lint] Lightweight classification touches high-risk domain paths."
      echo "  High-risk paths: sync, auth, entitlement, cedar, ticket, permission"
      echo "  Consider using SPDD: full for these changes."
    fi
  fi
fi

# --- Check 3: AST-based structural change detection (tree-sitter) ---
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
if command -v node >/dev/null 2>&1; then
  node "$SCRIPT_DIR/advisory-spdd-lint-ast.mjs" --staged 2>/dev/null || true
fi

exit 0
