#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

# Hook input is JSON on stdin. Run formatter only for edit-like tool events.
payload="$(cat)"

if echo "$payload" | grep -Eiq 'apply_patch|create_file|replace_string_in_file|multi_replace_string_in_file|insert_edit_into_file|delete_file|rename_file|edit_notebook_file'; then
  exec "$REPO_ROOT/scripts/format-changes.sh" --changed-only --no-clippy
fi

echo "PostToolUse: non-edit tool event, skipping format pass."
