#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"

openapi_json_file="packages/web/src/client/generated/openapi.json"
openapi_ts_file="packages/web/src/client/generated/openapi.d.ts"
openapi_zod_file="packages/web/src/client/generated/openapi.zod.mts"

hash_before_json="$(sha256sum "$openapi_json_file" 2>/dev/null | awk '{print $1}')"
hash_before_ts="$(sha256sum "$openapi_ts_file" 2>/dev/null | awk '{print $1}')"
hash_before_zod="$(sha256sum "$openapi_zod_file" 2>/dev/null | awk '{print $1}')"

pnpm generate:openapi >/dev/null

hash_after_json="$(sha256sum "$openapi_json_file" 2>/dev/null | awk '{print $1}')"
hash_after_ts="$(sha256sum "$openapi_ts_file" 2>/dev/null | awk '{print $1}')"
hash_after_zod="$(sha256sum "$openapi_zod_file" 2>/dev/null | awk '{print $1}')"

if [ "$hash_before_json" != "$hash_after_json" ] || [ "$hash_before_ts" != "$hash_after_ts" ] || [ "$hash_before_zod" != "$hash_after_zod" ]; then
  echo "OpenAPI generated files are out of date."
  echo "Run: pnpm generate:openapi"
  # The diff is what the author needs to act on, and a CI log is where they read
  # it: without it, finding which field drifted costs a local regeneration.
  git --no-pager diff --stat -- "$openapi_json_file" "$openapi_ts_file" "$openapi_zod_file" 2> /dev/null || true
  git --no-pager diff --unified=3 -- "$openapi_json_file" "$openapi_ts_file" "$openapi_zod_file" 2> /dev/null || true
  exit 1
fi

echo "OpenAPI generated files are up to date."
