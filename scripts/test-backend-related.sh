#!/usr/bin/env bash
# Usage: pnpm test:backend:related <file-path>
# Auto-selects relevant backend tests based on the changed file.
#
# Strategy:
#   1. Always run unit tests (--lib) as a fast gate
#   2. If the file is a test binary, run only that binary
#   3. If the file is source, map it to likely integration tests
#   4. Fall back to all integration tests for unmapped source files

set -euo pipefail

FILE="${1:-}"

if [ -z "$FILE" ]; then
  echo "Usage: pnpm test:backend:related <file-path>"
  echo "Example: pnpm test:backend:related packages/backend/src/reconciler/engine.rs"
  exit 1
fi

BOLD="$(tput bold 2>/dev/null || true)"
RESET="$(tput sgr0 2>/dev/null || true)"

step() { echo "${BOLD}==> $*${RESET}"; }
fail() { echo "ERROR: $*" >&2; exit 1; }

# ---------------------------------------------------------------------------
# 1. Always run unit tests (<1s)
# ---------------------------------------------------------------------------
step "Unit tests"
cargo nextest run --workspace --lib || fail "Unit tests failed"

# ---------------------------------------------------------------------------
# 2. If the file is itself a test, run it directly
# ---------------------------------------------------------------------------
if [[ "$FILE" == packages/backend/tests/*.rs ]]; then
  test_name="$(basename "$FILE" .rs)"
  step "Integration test: $test_name"
  exec cargo nextest run --workspace -p kinhive-backend --test "$test_name"
fi

if [[ "$FILE" == packages/protocol/tests/*.rs ]]; then
  test_name="$(basename "$FILE" .rs)"
  step "Protocol integration test: $test_name"
  exec cargo nextest run --workspace -p kinhive-protocol --test "$test_name"
fi

# ---------------------------------------------------------------------------
# 3. Map source files to relevant integration test binaries
#    Keys match against the start of the path relative to packages/backend/
#    Values are space-separated test binary names (filename sans .rs).
# ---------------------------------------------------------------------------

declare -A MAP

# Single-file modules
MAP["src/reconciler"]="mirror_reconciliation"
MAP["src/protocol/auth.rs"]="auth_hook api_authorization api_trust"
MAP["src/config.rs"]="api_node_info"
MAP["src/protocol/blob_auth.rs"]="e2e_sync e2e_backend_multi_app"
MAP["src/api_types.rs"]="api_authorization api_entitlements api_grants api_invites api_node_info api_peers api_shares api_sync api_tickets api_trust api_conflicts api_share_removal"

# Directories → likely integration test targets
MAP["src/domain"]="entitlement_tests reducer_tests api_tickets api_entitlements api_trust"
MAP["src/handlers"]="api_authorization api_entitlements api_grants api_invites api_node_info api_peers api_shares api_sync api_tickets api_trust api_conflicts api_share_removal join_pipeline_tests sync_session_recovery"
MAP["src/services"]="api_shares api_peers api_invites e2e_sync e2e_backend_multi_app multi_peer_download multi_source_download"
MAP["src/store"]="ticket_store_tests event_store_tests projection_cache_tests"
MAP["src/sync"]="api_sync e2e_sync mirror_reconciliation"
MAP["src/fs"]="notify_latency e2e_sync mirror_reconciliation"
MAP["src/protocol"]="e2e_sync api_trust"
MAP["src/sql"]="ticket_store_tests"

# Broad-catch entries (match last — these imply "all integration tests")
MAP["src/lib.rs"]=""
MAP["src/error.rs"]=""
MAP["src/main.rs"]="e2e_backend_multi_app"

# Strip the prefix so we can match against keys
relative="${FILE#packages/backend/}"

tests=""

# Walk the map; prefer longer (more specific) keys
while IFS= read -r key; do
  if [[ "$relative" == "$key" ]] || [[ "$relative" == "$key"/* ]]; then
    tests="${MAP[$key]}"
    break
  fi
done < <(for k in "${!MAP[@]}"; do echo "$k"; done | sort -r)

if [ -z "$tests" ]; then
  # Unmapped source file — run all integration tests
  step "All integration tests (unmapped source: $relative)"
  exec cargo nextest run --workspace --tests
fi

# Empty value set means "all"
if [ -z "$tests" ]; then
  step "All integration tests"
  exec cargo nextest run --workspace --tests
fi

# Build a nextest filter expression: binary(=A) + binary(=B) + ...
filter=""
for t in $tests; do
  if [ -z "$filter" ]; then
    filter="binary(=$t)"
  else
    filter="$filter + binary(=$t)"
  fi
done

step "Related integration tests: $tests"
exec cargo nextest run --workspace -p kinhive-backend -E "$filter"
