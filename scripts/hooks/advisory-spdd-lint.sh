#!/bin/sh
# Advisory SPDD lint — warns about potential workflow gaps.
# Always enabled. Non-blocking: always exits 0.
#
# Checks:
# 1. Lightweight classification touching high-risk domains (only when commit msg available)
#
# Behavior-change detection (path heuristic + tree-sitter AST) lives in
# scripts/hooks/commitmsg-spdd-instruction-gate.sh, where the Behavior-Changed:
# trailer can answer the single warning and every fire is recorded as an
# Advisory-Fire: trailer (counted by scripts/advisory-fire-rate.sh).
set -eu

# --- SPDD archive nudge (advisory, never blocks) ---
bash scripts/spdd-archive.sh check --quiet || true

staged_files="$(git diff --cached --name-only --diff-filter=ACMR)"

# --- Check 1: Lightweight on high-risk paths ---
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

exit 0
