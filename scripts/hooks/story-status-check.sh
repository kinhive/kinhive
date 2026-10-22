#!/bin/sh
# Validate that all requirements stories have a ## Status section
# with a recognized State value from the canonical set.
#
# BLOCKING: fails the commit on missing/unknown state. Rationale: the
# dashboard generator silently defaults unrecognized states to 📐
# (Defined), which masks bugs. A small canonical set keeps the
# generator honest and the backlog readable.
#
# Detection technique: shell regex on `^- State: ...` lines, anchored
# (no fuzzy match). Limitation: does not validate that State and
# Readiness are mutually consistent — that's a Phase 5 advisory job.
#
# Triggered from lefthook pre-commit when requirements/** is staged
# (see lefthook.yml :: requirements-dashboard). Validates the full
# working tree so a stale story can't slip through by being unstaged.
set -eu

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
. "$SCRIPT_DIR/../spdd-common.sh"

# Canonical state set now lives in scripts/spdd-common.sh (single source, shared
# with scripts/generate-requirements-dashboard.sh and scripts/spdd-archive.sh).
ALLOWED_STATES="$SPDD_ALLOWED_STATES"

failed=0
for f in requirements/\[User-story-*\]*.md; do
  [ -f "$f" ] || continue
  if ! grep -q '^## Status' "$f"; then
    echo "[story-status] BLOCK: $f is missing a '## Status' section."
    echo "  Add: ## Status / - State: <one of: $ALLOWED_STATES>"
    failed=1
    continue
  fi
  state="$(sed -n '/^## Status/,/^## [^S]/p' "$f" | grep -m1 'State:' | sed 's/.*State: //' || true)"
  if [ -z "$state" ]; then
    echo "[story-status] BLOCK: $f has ## Status but no 'State:' line."
    echo "  Allowed: $ALLOWED_STATES"
    failed=1
    continue
  fi
  # Anchored, case-sensitive match against the canonical set. Trailing
  # whitespace tolerated; trailing prose (e.g. "Partial — phase 1 done")
  # is not — those should move to the Readiness line.
  if ! printf '%s' "$state" | grep -qE "^($ALLOWED_STATES)[[:space:]]*$"; then
    echo "[story-status] BLOCK: $f has unrecognized State: '$state'"
    echo "  Allowed: $ALLOWED_STATES"
    echo "  Move qualifiers (e.g. 'Phase 1 done') to the Readiness line."
    failed=1
  fi
done

exit "$failed"
