#!/usr/bin/env bash
# scripts/tests/compose-logging.test.sh
#
# The compose logging gate is the only thing that keeps a service from growing
# its container log until the disk fills, and a compose file is edited by hand:
# prove the gate both passes a bounded stack and names each way a service can
# lose its bound.
#
#   bash scripts/tests/compose-logging.test.sh
set -uo pipefail

gate="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/check-compose-logging.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

failures=0
pass() { printf 'ok   %s\n' "$1"; }
fail() {
    printf 'FAIL %s: %s\n' "$1" "$2"
    failures=$((failures + 1))
}

# 1. The repository's own compose files are bounded.
if out=$(bash "$gate" 2>&1); then
    pass "the repository compose files are bounded ($out)"
else
    fail "repository compose files" "$out"
fi

# 2. A stack whose services all carry the block passes.
cat >"$work/good.yml" <<'YAML'
services:
  api:
    image: example/api:latest
    logging:
      options:
        max-size: 10m
        max-file: "3"
    ports:
      - "8080:8080"
  ui:
    image: example/ui:latest
    logging:
      options:
        max-size: 10m
        max-file: "3"
YAML
if out=$(bash "$gate" "$work/good.yml" 2>&1); then
    pass "a bounded stack passes (2 services)"
else
    fail "bounded stack" "$out"
fi

# 3. A service without the block fails, and the message names it.
cat >"$work/missing.yml" <<'YAML'
services:
  api:
    image: example/api:latest
    logging:
      options:
        max-size: 10m
        max-file: "3"
  worker:
    image: example/worker:latest
YAML
out=$(bash "$gate" "$work/missing.yml" 2>&1)
if [ $? -ne 0 ] && printf '%s' "$out" | grep -q 'service worker has no logging: block'; then
    pass "a service without the block fails and is named"
else
    fail "missing block" "$out"
fi

# 4. `logging:` without `options:` fails.
cat >"$work/no-options.yml" <<'YAML'
services:
  api:
    image: example/api:latest
    logging:
      driver: json-file
YAML
out=$(bash "$gate" "$work/no-options.yml" 2>&1)
if [ $? -ne 0 ] && printf '%s' "$out" | grep -q 'declares logging: without options:'; then
    pass "logging: without options: fails"
else
    fail "no options" "$out"
fi

# 5. A missing max-file fails.
cat >"$work/no-max-file.yml" <<'YAML'
services:
  api:
    image: example/api:latest
    logging:
      options:
        max-size: 10m
YAML
out=$(bash "$gate" "$work/no-max-file.yml" 2>&1)
if [ $? -ne 0 ] && printf '%s' "$out" | grep -q 'declares no numeric max-file'; then
    pass "a missing max-file fails"
else
    fail "no max-file" "$out"
fi

# 6. A non-numeric max-file fails: `max-file: unlimited` is not a bound.
cat >"$work/bad-max-file.yml" <<'YAML'
services:
  api:
    image: example/api:latest
    logging:
      options:
        max-size: 10m
        max-file: unlimited
YAML
out=$(bash "$gate" "$work/bad-max-file.yml" 2>&1)
if [ $? -ne 0 ] && printf '%s' "$out" | grep -q 'declares no numeric max-file'; then
    pass "a non-numeric max-file fails"
else
    fail "non-numeric max-file" "$out"
fi

# 7. A max-size elsewhere in the service does not satisfy the logging block.
cat >"$work/decoy.yml" <<'YAML'
services:
  api:
    image: example/api:latest
    environment:
      max-size: 10m
    logging:
      options:
        max-file: "3"
YAML
out=$(bash "$gate" "$work/decoy.yml" 2>&1)
if [ $? -ne 0 ] && printf '%s' "$out" | grep -q 'declares no max-size'; then
    pass "a max-size outside the logging block does not count"
else
    fail "decoy max-size" "$out"
fi

# 8. A missing file is reported, not silently skipped.
out=$(bash "$gate" "$work/absent.yml" 2>&1)
if [ $? -ne 0 ] && printf '%s' "$out" | grep -q 'not found'; then
    pass "a missing compose file is reported"
else
    fail "missing file" "$out"
fi

echo
if [ "$failures" -gt 0 ]; then
    printf 'compose-logging: %d check(s) failed\n' "$failures"
    exit 1
fi
printf 'compose-logging: all checks passed\n'
