#!/bin/sh
# Validate that all staged requirement stories have a ## Status section
# with a recognized State value.
# Non-blocking: warns but does not fail the commit.
set -eu

staged_stories="$(git diff --cached --name-only --diff-filter=ACMR | grep '^requirements/\[User-story-' || true)"

if [ -z "$staged_stories" ]; then
  exit 0
fi

ALLOWED_STATES="Defined|Draft|Proposed|In Progress|Partial|Implemented|Completed|Done|Blocked|Deferred|Not ready"

for f in $staged_stories; do
  [ -f "$f" ] || continue
  if ! grep -q '^## Status' "$f"; then
    echo "[story-status] WARNING: $f is missing a '## Status' section."
    echo "  Add: ## Status / - State: <one of: $ALLOWED_STATES>"
    continue
  fi
  state="$(sed -n '/^## Status/,/^## [^S]/p' "$f" | grep -m1 'State:' | sed 's/.*State: //' || true)"
  if [ -z "$state" ]; then
    echo "[story-status] WARNING: $f has ## Status but no 'State:' line."
    continue
  fi
  state_lower="$(echo "$state" | tr '[:upper:]' '[:lower:]')"
  if ! echo "$state_lower" | grep -qiE "^(defined|draft|proposed|in progress|partial|implemented|completed|done|blocked|deferred|not ready)"; then
    echo "[story-status] WARNING: $f has unrecognized State: '$state'"
    echo "  Allowed: $ALLOWED_STATES"
  fi
done

exit 0
