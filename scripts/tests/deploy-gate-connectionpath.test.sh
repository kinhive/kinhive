#!/usr/bin/env bash
# Verify the deploy gate's connectionpath verdict across peer sets (Story 459).
#
# `connectionPath` is advisory — an idle peer reports `unknown` — so the verdict
# must warn on it instead of failing a healthy host, while a peer whose sync
# reports an error still fails the gate. The verdict is reachable without a host
# through `deploy-gate.sh --connectionpath-verdict`, which is the same function
# a live run calls.
#
#   bash scripts/tests/deploy-gate-connectionpath.test.sh
set -euo pipefail

gate="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/deploy-gate.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

failures=0
pass() { printf 'ok   %s\n' "$1"; }
fail() {
  printf 'FAIL %s: %s\n' "$1" "$2"
  failures=$((failures + 1))
}

# verdict <peers.json> — prints "<verdict>\t<detail>", or "<exit>\t<output>"
# when the gate exits non-zero.
verdict() {
  local out rc=0
  out=$("$gate" --connectionpath-verdict <"$1" 2>&1) || rc=$?
  if [ "$rc" -ne 0 ]; then
    printf '%s\t%s' "$rc" "$out"
    return 0
  fi
  printf '%s' "$out"
}

expect() { # <case> <peers.json> <verdict> <detail substring>...
  local case_name="$1" file="$2" want="$3" got detail
  shift 3
  got=$(verdict "$file")
  detail="${got#*$'\t'}"
  if [ "${got%%$'\t'*}" != "$want" ]; then
    fail "$case_name" "expected verdict $want, got: $got"
    return
  fi
  local needle
  for needle in "$@"; do
    case "$detail" in
      *"$needle"*) ;;
      *)
        fail "$case_name" "detail does not carry '$needle': $got"
        return
        ;;
    esac
  done
  pass "$case_name ($want: $detail)"
}

# 1. An idle peer reads `unknown`; that is advisory and must not fail the gate.
cat >"$work/unknown.json" <<'JSON'
[
  {"peerId": "peer-idle", "shareCount": 1, "connectionPath": "unknown", "syncState": "idle", "transferDirection": "upload"},
  {"peerId": "peer-busy", "shareCount": 2, "connectionPath": "direct", "syncState": "syncing", "transferDirection": "download"}
]
JSON
expect "an unknown path beside a direct one warns" "$work/unknown.json" WARN \
  "1 unknown" "syncState idle=1, syncing=1"

# 2. Every peer on a direct path passes.
cat >"$work/direct.json" <<'JSON'
[
  {"peerId": "peer-a", "shareCount": 1, "connectionPath": "direct", "syncState": "completed", "transferDirection": "upload"},
  {"peerId": "peer-b", "shareCount": 2, "connectionPath": "direct", "syncState": "idle", "transferDirection": "download"}
]
JSON
expect "a direct peer set passes" "$work/direct.json" PASS "2 direct, 0 relay, 0 unknown"

# 3. A relay-only peer set is a degraded path, not a broken one: warn, don't fail.
cat >"$work/relay.json" <<'JSON'
[
  {"peerId": "peer-a", "shareCount": 1, "connectionPath": "relay", "syncState": "idle", "transferDirection": "upload"},
  {"peerId": "peer-b", "shareCount": 2, "connectionPath": "relay", "syncState": "completed", "transferDirection": "download"}
]
JSON
expect "a relay-only peer set warns" "$work/relay.json" WARN "2 relay, 0 unknown" "relay-only"

# 4. No peers yet is a skip, not a pass and not a failure.
printf '[]\n' >"$work/empty.json"
expect "an empty peer set skips" "$work/empty.json" SKIP "no peers joined yet"

# 5. A genuinely broken transport still fails: the peer's own sync verdict is
#    the signal, because connectionPath cannot tell an idle peer from a broken
#    one. A peer that reports syncState=error is one whose content could not be
#    fetched, whatever the path says.
cat >"$work/broken.json" <<'JSON'
[
  {"peerId": "peer-broken", "shareCount": 3, "connectionPath": "direct", "syncState": "error", "transferDirection": "upload"},
  {"peerId": "peer-idle", "shareCount": 1, "connectionPath": "unknown", "syncState": "idle", "transferDirection": "upload"}
]
JSON
got=$(verdict "$work/broken.json")
if [ "${got%%$'\t'*}" != 1 ]; then
  fail "a peer reporting syncState=error fails the gate" "expected exit 1, got: $got"
elif [[ "${got#*$'\t'}" != *"syncState=error"* ]] || [[ "${got#*$'\t'}" != *"peer-broken"* ]]; then
  fail "a peer reporting syncState=error fails the gate" "detail does not name the peer and its state: $got"
else
  pass "a peer reporting syncState=error fails the gate (${got#*$'\t'})"
fi

# 6. An unreadable peers document is a failure, not a silent pass.
printf 'not json\n' >"$work/garbage.json"
got=$(verdict "$work/garbage.json")
if [ "${got%%$'\t'*}" != 1 ]; then
  fail "a non-JSON peers document fails the gate" "expected exit 1, got: $got"
else
  pass "a non-JSON peers document fails the gate (${got#*$'\t'})"
fi

if [ "$failures" -gt 0 ]; then
  printf '%d test(s) failed\n' "$failures" >&2
  exit 1
fi
