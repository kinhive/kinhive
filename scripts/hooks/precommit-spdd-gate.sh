#!/bin/sh
set -eu

staged_files="$(git diff --cached --name-only --diff-filter=ACMR)"

if [ -z "$staged_files" ]; then
  exit 0
fi

# Source changes that usually indicate implementation work.
if ! printf '%s\n' "$staged_files" | grep -qE '^(packages/(backend|web)/src/|packages/backend/tests/|tests/e2e/)'; then
  exit 0
fi

# SPDD artifacts that satisfy full-flow expectations.
if printf '%s\n' "$staged_files" | grep -qE '^(requirements/|spdd/(analysis|prompt)/)'; then
  echo "[spdd-gate] SPDD artifacts detected in staged changes."
  exit 0
fi

# Lightweight path requires explicit waiver note staged in the same commit.
if printf '%s\n' "$staged_files" | grep -qE '^spdd/review/lightweight-waiver\.md$'; then
  echo "[spdd-gate] Lightweight waiver detected."
  exit 0
fi

echo "[spdd-gate] Blocked: source/test changes detected without SPDD artifacts."
echo "[spdd-gate] Add staged updates under requirements/, spdd/analysis/, or spdd/prompt/."
echo "[spdd-gate] For true lightweight work, stage spdd/review/lightweight-waiver.md with reason and scope."
exit 1
