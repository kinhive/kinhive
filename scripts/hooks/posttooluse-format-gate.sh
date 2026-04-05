#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

# Hook input is JSON on stdin. Run formatter only for edit-like tool events.
payload="$(cat)"
tool_name="$(echo "$payload" | grep -Eo '"toolName"\s*:\s*"[^"]+"' | head -n1 | sed -E 's/.*"toolName"\s*:\s*"([^"]+)".*/\1/')"

if [ -z "$tool_name" ]; then
  tool_name="unknown"
fi

if echo "$payload" | grep -Eiq 'apply_patch|create_file|replace_string_in_file|multi_replace_string_in_file|insert_edit_into_file|delete_file|rename_file|edit_notebook_file'; then
  echo "PostToolUse: tool=${tool_name} decision=run-format" >&2
  exec "$REPO_ROOT/scripts/format-changes.sh" --changed-only --no-clippy
fi

echo "PostToolUse: tool=${tool_name} decision=skip-format" >&2
