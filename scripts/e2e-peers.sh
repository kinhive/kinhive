#!/usr/bin/env bash
#
# Process-layer peer harness for the three-peer scenarios (Story 70, AC 11).
#
# Starts N real backend binaries on free ports and drives the transitivity and
# swarm scenarios through the public HTTP API, so a scenario can run against the
# process layer instead of the in-process test router. E2E_PEERS_BIN points the
# harness at the exact artifact a deploy ships.
#
# Usage:
#   scripts/e2e-peers.sh up   [--peers N]
#   scripts/e2e-peers.sh run  <transitivity|swarm|c2|all> [--peers N] [--keep]
#   scripts/e2e-peers.sh down
#   scripts/e2e-peers.sh status
#
# Run root layout (see E2E_PEERS_ROOT below):
#   <root>/peers/<name>/data     IROH_DATA_DIR: node identity, doc and blob stores
#   <root>/peers/<name>/mirror   share source / mirror root handed to the API
#   <root>/logs/<name>.log       stdout and stderr of that peer
#   <root>/expected/<scenario>   reference bytes the scenario compares mirrors against
#   <root>/peers.tsv             name, pid, HTTP port, Iroh UDP port, admin token
#
# Every peer gets its own HTTP port, Iroh UDP port, data directory, mirror root
# and admin bearer token; nothing is shared between peers on disk or on the wire.
#
# Environment:
#   E2E_PEERS_BIN            backend binary (default: target/release/kinhive-backend)
#   E2E_PEERS_ROOT           run root (default: a fresh mktemp -d)
#   E2E_PEERS_STATE          state file holding the active root
#   E2E_PEERS_READY_TIMEOUT  seconds to wait for /api/nodeInfo (default 60)
#   E2E_PEERS_SYNC_TIMEOUT   seconds to wait for one mirror to converge (default 120)
#   E2E_PEERS_SHUTDOWN_GRACE seconds between SIGTERM and SIGKILL (default 15)
#   RUST_LOG                 forwarded to every peer (default: kinhive_backend=info,warn)

set -euo pipefail

REPO_ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)

BIN=${E2E_PEERS_BIN:-$REPO_ROOT/target/release/kinhive-backend}
STATE_FILE=${E2E_PEERS_STATE:-${TMPDIR:-/tmp}/e2e-peers-$(id -u).state}
READY_TIMEOUT=${E2E_PEERS_READY_TIMEOUT:-60}
SYNC_TIMEOUT=${E2E_PEERS_SYNC_TIMEOUT:-120}
SHUTDOWN_GRACE=${E2E_PEERS_SHUTDOWN_GRACE:-15}
MARKER=E2E_PEERS_RUN

PEER_COUNT=3
PEERS_EXPLICIT=0
KEEP_ROOT=0
ROOT=""
CHECKS_PASSED=0
CHECKS_FAILED=0

say() { printf '%s\n' "$*"; }
ok() { CHECKS_PASSED=$((CHECKS_PASSED + 1)); printf '[ok]   %s\n' "$*"; }
bad() { CHECKS_FAILED=$((CHECKS_FAILED + 1)); printf '[FAIL] %s\n' "$*"; }
die() {
  printf 'e2e-peers: %s\n' "$*" >&2
  exit 2
}

usage() {
  cat >&2 <<'USAGE'
scripts/e2e-peers.sh up   [--peers N]
scripts/e2e-peers.sh run  <transitivity|swarm|c2|all> [--peers N] [--keep]
scripts/e2e-peers.sh down
scripts/e2e-peers.sh status

Starts N backend binaries on free ports (default 3), each with its own data
directory, mirror root, HTTP port, Iroh UDP port and admin token, then drives
the requested scenario through the public HTTP API. `down` stops every peer,
verifies no process still carries the run root, and removes the run root.
USAGE
  exit 2
}

# ── small helpers ───────────────────────────────────────────────────────────

peer_name() { printf '%s' "$(printf "\\$(printf '%03o' $((97 + $1)))")"; }

# Peer name for a run of any size: a…z for the first 26 peers (the names the
# scenarios hardcode), then p26, p27, … so a 51-peer run has no collisions.
peer_label() { # index
  if [ "$1" -lt 26 ]; then
    peer_name "$1"
  else
    printf 'p%s' "$1"
  fi
}

new_token() { node -e 'process.stdout.write(require("node:crypto").randomBytes(32).toString("hex"))'; }

random_file() { # path size
  mkdir -p -- "$(dirname -- "$1")"
  head -c "$2" /dev/urandom >"$1"
}

is_alive() {
  local pid=${1:-}
  if [ -z "$pid" ]; then
    return 1
  fi
  local stat
  stat=$(ps -o stat= -p "$pid" 2>/dev/null || true)
  if [ -z "$stat" ]; then
    return 1
  fi
  case $stat in
  Z*) return 1 ;;
  esac
  return 0
}

peer_col() { # name column
  awk -F'\t' -v name="$1" -v col="$2" '$1 == name { print $col }' "$ROOT/peers.tsv"
}

# Number of live processes still carrying this run root in their environment.
count_strays() {
  local root=$1 count=0 pid
  if [ -z "$root" ] || [ ! -d /proc ]; then
    printf '0'
    return 0
  fi
  for pid in /proc/[0-9]*; do
    pid=${pid#/proc/}
    if [ -r "/proc/$pid/environ" ] && tr '\0' '\n' <"/proc/$pid/environ" | grep -qxF "$MARKER=$root"; then
      count=$((count + 1))
      printf '  stray: pid %s\n' "$pid" >&2
    fi
  done
  printf '%s' "$count"
}

# ── port allocation ─────────────────────────────────────────────────────────

# Prints one "<http> <iroh>" line per peer. The ports are bound here, held until
# every port of the batch is chosen, then released for the peers to claim.
allocate_ports() {
  node -e '
    const net = require("node:net");
    const dgram = require("node:dgram");
    const wanted = Number(process.argv[1]);
    const held = [];
    const freeTcp = () => new Promise((resolve, reject) => {
      const srv = net.createServer();
      srv.unref();
      srv.once("error", reject);
      srv.listen(0, "127.0.0.1", () => { held.push(srv); resolve(srv.address().port); });
    });
    const freeUdp = () => new Promise((resolve, reject) => {
      const sock = dgram.createSocket("udp4");
      sock.once("error", reject);
      sock.bind(0, "127.0.0.1", () => { held.push(sock); resolve(sock.address().port); });
    });
    (async () => {
      const pairs = [];
      for (let i = 0; i < wanted; i += 1) pairs.push([await freeTcp(), await freeUdp()]);
      for (const handle of held) handle.close();
      for (const [http, iroh] of pairs) process.stdout.write(`${http} ${iroh}\n`);
    })().catch((err) => { process.stderr.write(`${err}\n`); process.exit(1); });
  ' "$1"
}

# ── lifecycle ───────────────────────────────────────────────────────────────

active_peers_in() { # root
  local root=$1 alive=0 name pid
  if [ ! -f "$root/peers.tsv" ]; then
    printf '0'
    return 0
  fi
  while IFS=$'\t' read -r name pid _; do
    if is_alive "${pid:-}"; then
      alive=$((alive + 1))
    fi
  done <"$root/peers.tsv"
  printf '%s' "$alive"
}

cmd_up() {
  if [ -f "$STATE_FILE" ]; then
    local previous
    previous=$(cat "$STATE_FILE")
    if [ -n "$previous" ] && [ -d "$previous" ] && [ "$(active_peers_in "$previous")" -gt 0 ]; then
      die "a peer run is already active at $previous — run 'scripts/e2e-peers.sh down' first"
    fi
    say "reaping stale run state ($previous)"
    if [ -n "$previous" ] && [ -d "$previous" ]; then
      local stale
      stale=$(count_strays "$previous")
      if [ "$stale" -gt 0 ]; then
        die "$stale process(es) still carry $previous; stop them before starting a new run"
      fi
      rm -rf -- "$previous"
    fi
    rm -f -- "$STATE_FILE"
  fi

  if [ ! -x "$BIN" ]; then
    die "backend binary not found at $BIN
Build one (light release profile keeps the link inside this container's memory):
  CARGO_PROFILE_RELEASE_OPT_LEVEL=0 CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_LTO=off \\
    cargo build --release --manifest-path packages/backend/Cargo.toml --bin kinhive-backend
or point E2E_PEERS_BIN at a binary."
  fi

  ROOT=${E2E_PEERS_ROOT:-$(mktemp -d "${TMPDIR:-/tmp}/e2e-peers.XXXXXX")}
  mkdir -p -- "$ROOT/logs" "$ROOT/peers" "$ROOT/expected"
  : >"$ROOT/peers.tsv"
  printf '%s\n' "$ROOT" >"$STATE_FILE"

  local -a names=()
  local i
  for ((i = 0; i < PEER_COUNT; i++)); do
    names+=("$(peer_label "$i")")
  done

  local -a ports=()
  mapfile -t ports < <(allocate_ports "$PEER_COUNT")
  if [ "${#ports[@]}" -ne "$PEER_COUNT" ]; then
    die "port allocation returned ${#ports[@]} of $PEER_COUNT pairs"
  fi

  say "starting $PEER_COUNT peers from $BIN"
  local name http udp token pid
  for i in "${!names[@]}"; do
    name=${names[$i]}
    read -r http udp <<<"${ports[$i]}"
    token=$(new_token)
    mkdir -p -- "$ROOT/peers/$name/data" "$ROOT/peers/$name/mirror"
    (
      cd "$ROOT" || exit 1
      exec env \
        IROH_DATA_DIR="$ROOT/peers/$name/data" \
        BACKEND_STATS_PORT="$http" \
        BACKEND_STATS_HOST=127.0.0.1 \
        IROH_BIND_PORT="$udp" \
        BACKEND_ADMIN_TOKEN="$token" \
        RUST_LOG="${RUST_LOG:-kinhive_backend=info,warn}" \
        "$MARKER=$ROOT" \
        "$BIN"
    ) >>"$ROOT/logs/$name.log" 2>&1 &
    pid=$!
    printf '%s\t%s\t%s\t%s\t%s\n' "$name" "$pid" "$http" "$udp" "$token" >>"$ROOT/peers.tsv"
  done

  local failures=0
  for name in "${names[@]}"; do
    if ! wait_ready "$name"; then
      failures=$((failures + 1))
    fi
  done
  if [ "$failures" -gt 0 ]; then
    for name in "${names[@]}"; do
      printf -- '--- %s.log (tail) ---\n' "$name" >&2
      tail -n 15 "$ROOT/logs/$name.log" >&2 || true
    done
    teardown || true
    die "$failures peer(s) never answered /api/nodeInfo"
  fi

  local probe_port probe_status
  probe_port=$(peer_col "${names[0]}" 3)
  probe_status=$(curl --silent --output /dev/null --max-time 10 -w '%{http_code}' \
    "http://127.0.0.1:${probe_port}/api/nodeInfo" || true)
  if [ "$probe_status" != "401" ]; then
    teardown || true
    die "peer ${names[0]} answered /api/nodeInfo with HTTP $probe_status without a bearer token; the harness assumes an authenticated control plane"
  fi

  say ""
  say "run root: $ROOT"
  printf '  %-4s %-8s %-24s %-14s %-18s %s\n' peer pid http iroh node mirror
  for name in "${names[@]}"; do
    printf '  %-4s %-8s %-24s %-14s %-18s %s\n' \
      "$name" "$(peer_col "$name" 2)" \
      "127.0.0.1:$(peer_col "$name" 3)" "udp:$(peer_col "$name" 4)" \
      "$(peer_node_id "$name")" "$ROOT/peers/$name/mirror"
  done
  say "  unauthenticated /api/nodeInfo is rejected (HTTP 401)"
  say ""
}

peer_node_id() { # name
  cut -f1 "$ROOT/peers/$1/node" 2>/dev/null || printf '%s' '-'
}

wait_ready() { # name
  local name=$1 port pid deadline
  port=$(peer_col "$name" 3)
  pid=$(peer_col "$name" 2)
  deadline=$((SECONDS + READY_TIMEOUT))
  while ((SECONDS < deadline)); do
    if ! is_alive "$pid"; then
      printf 'peer %s exited before answering (see %s/logs/%s.log)\n' "$name" "$ROOT" "$name" >&2
      return 1
    fi
    if api_call "$name" GET /api/nodeInfo && [ "$HTTP_STATUS" = "200" ]; then
      printf '%s\n' "$HTTP_BODY" | node -e '
        let raw = "";
        process.stdin.on("data", (d) => { raw += d; }).on("end", () => {
          const body = JSON.parse(raw);
          process.stdout.write(`${body.nodeId}\t${(body.nodeAddr?.addresses ?? []).join(",")}\n`);
        });
      ' >"$ROOT/peers/$name/node" 2>/dev/null || true
      return 0
    fi
    sleep 0.2
  done
  printf 'peer %s never answered on 127.0.0.1:%s within %ss\n' "$name" "$port" "$READY_TIMEOUT" >&2
  return 1
}

teardown() {
  local root=${ROOT:-}
  if [ -z "$root" ] || [ ! -d "$root" ]; then
    rm -f -- "$STATE_FILE"
    say "teardown: nothing to stop"
    return 0
  fi

  local total=0 name pid
  if [ -f "$root/peers.tsv" ]; then
    total=$(wc -l <"$root/peers.tsv" | tr -d ' ')
    while IFS=$'\t' read -r name pid _; do
      if is_alive "${pid:-}"; then
        kill -TERM "$pid" 2>/dev/null || true
      fi
    done <"$root/peers.tsv"
    local deadline=$((SECONDS + SHUTDOWN_GRACE))
    while ((SECONDS < deadline)); do
      if [ "$(active_peers_in "$root")" -eq 0 ]; then
        break
      fi
      sleep 0.2
    done
    while IFS=$'\t' read -r name pid _; do
      if is_alive "${pid:-}"; then
        kill -KILL "$pid" 2>/dev/null || true
      fi
    done <"$root/peers.tsv"
    while IFS=$'\t' read -r name pid _; do
      wait "$pid" 2>/dev/null || true
    done <"$root/peers.tsv"
  fi

  local survivors
  survivors=$(active_peers_in "$root")
  local strays
  strays=$(count_strays "$root")

  if [ "$KEEP_ROOT" -eq 1 ]; then
    say "teardown: $total/$total processes exited, $strays stray, root kept at $root"
    rm -f -- "$STATE_FILE"
    return 0
  fi

  rm -rf -- "$root"
  rm -f -- "$STATE_FILE"
  if [ -e "$root" ]; then
    printf 'teardown: %s survived removal\n' "$root" >&2
    return 1
  fi
  strays=$(count_strays "$root")
  say "teardown: $((total - survivors))/$total processes exited, $survivors survivor, $strays stray, root removed"
  if [ "$survivors" -ne 0 ] || [ "$strays" -ne 0 ]; then
    return 1
  fi
}

cmd_down() {
  if [ ! -f "$STATE_FILE" ]; then
    say "no active peer run"
    return 0
  fi
  ROOT=$(cat "$STATE_FILE")
  teardown
}

cmd_status() {
  if [ ! -f "$STATE_FILE" ]; then
    say "no active peer run"
    return 0
  fi
  ROOT=$(cat "$STATE_FILE")
  local name pid alive=0 total=0
  while IFS=$'\t' read -r name pid _; do
    total=$((total + 1))
    if is_alive "$pid"; then
      alive=$((alive + 1))
      printf '  %-4s pid %-8s up   http 127.0.0.1:%s\n' "$name" "$pid" "$(peer_col "$name" 3)"
    else
      printf '  %-4s pid %-8s down\n' "$name" "$pid"
    fi
  done <"$ROOT/peers.tsv"
  say "run root $ROOT: $alive/$total peers up"
}

# ── HTTP + JSON helpers ─────────────────────────────────────────────────────

# Fills HTTP_STATUS and HTTP_BODY. Transport failures surface as status 000 so
# the caller decides whether that is a scenario failure or an expected refusal.
api_call() { # name method path [json body]
  local name=$1 method=$2 path=$3 body=${4:-}
  local port token
  port=$(peer_col "$name" 3)
  token=$(peer_col "$name" 5)
  if [ -z "$port" ]; then
    HTTP_STATUS=000
    HTTP_BODY=""
    return 0
  fi
  local auth_header
  printf -v auth_header 'Authorization: %s %s' 'Bearer' "$token"
  local -a args=(
    --silent --show-error --max-time 30
    -X "$method"
    -H "$auth_header"
    -H "Content-Type: application/json"
    -w '\n%{http_code}'
    "http://127.0.0.1:${port}${path}"
  )
  if [ -n "$body" ]; then
    args+=(--data-binary "$body")
  fi
  local raw
  if ! raw=$(curl "${args[@]}" 2>/dev/null); then
    HTTP_STATUS=000
    HTTP_BODY=""
    return 0
  fi
  HTTP_STATUS=${raw##*$'\n'}
  HTTP_BODY=${raw%$'\n'*}
  return 0
}

# Prints the value at a dotted path ("a.b.0.c"); empty output when absent.
jget() { # json path
  printf '%s' "$1" | node -e '
    let raw = "";
    process.stdin.on("data", (d) => { raw += d; }).on("end", () => {
      let value;
      try { value = JSON.parse(raw); } catch { process.exit(1); }
      for (const key of process.argv[1].split(".")) {
        if (value === null || value === undefined) break;
        value = Array.isArray(value) ? value[Number(key)] : value[key];
      }
      if (value === undefined || value === null) process.exit(1);
      process.stdout.write(typeof value === "string" ? value : JSON.stringify(value));
    });
  ' "$2"
}

# Prints the `mode` of the newest issued ticket for `share_id`.
ticket_mode() { # json share_id
  printf '%s' "$1" | node -e '
    let raw = "";
    process.stdin.on("data", (d) => { raw += d; }).on("end", () => {
      const shareId = process.argv[1];
      const hits = JSON.parse(raw).filter((item) => item.shareId === shareId);
      const last = hits[hits.length - 1];
      process.stdout.write(last ? last.mode : "");
    });
  ' "$2"
}

# Prints the listed capability for `share_id`, or nothing when it is not listed.
share_capability() { # json share_id
  printf '%s' "$1" | node -e '
    let raw = "";
    process.stdin.on("data", (d) => { raw += d; }).on("end", () => {
      const shareId = process.argv[1];
      const hit = JSON.parse(raw).find((item) => item.id === shareId);
      process.stdout.write(hit?.capability ?? "");
    });
  ' "$2"
}

# ── assertions ──────────────────────────────────────────────────────────────

expect_status() { # message wanted-status...
  local message=$1
  shift
  local wanted
  for wanted in "$@"; do
    if [ "$HTTP_STATUS" = "$wanted" ]; then
      ok "$message (HTTP $HTTP_STATUS)"
      return 0
    fi
  done
  bad "$message — expected HTTP $*, got $HTTP_STATUS: ${HTTP_BODY:0:400}"
  return 1
}

expect_eq() { # message expected actual
  local message=$1 wanted=$2 actual=${3:-}
  if [ "$wanted" = "$actual" ]; then
    ok "$message: $actual"
    return 0
  fi
  bad "$message — expected '$wanted', got '$actual'"
  return 1
}

expect_at_least() { # message minimum actual
  local message=$1 minimum=$2 actual=${3:-0}
  if [ -n "$actual" ] && [ "$actual" -ge "$minimum" ] 2>/dev/null; then
    ok "$message: $actual"
    return 0
  fi
  bad "$message — expected at least $minimum, got '${actual:-<none>}'"
  return 1
}

expect_file_matches() { # message path reference [timeout]
  local message=$1 path=$2 reference=$3 timeout=${4:-$SYNC_TIMEOUT}
  local deadline=$((SECONDS + timeout)) size
  size=$(wc -c <"$reference" | tr -d ' ')
  while ((SECONDS < deadline)); do
    if [ -f "$path" ] && cmp -s -- "$path" "$reference"; then
      ok "$message: $path matches $size bytes"
      return 0
    fi
    sleep 0.25
  done
  bad "$message — $path never matched $reference (${size} bytes) within ${timeout}s"
  return 1
}

expect_tree_matches() { # message directory reference [timeout]
  local message=$1 dir=$2 reference=$3 timeout=${4:-$SYNC_TIMEOUT}
  local deadline=$((SECONDS + timeout))
  while ((SECONDS < deadline)); do
    if [ -d "$dir" ] && diff -r --brief -- "$dir" "$reference" >/dev/null 2>&1; then
      # A second look after a settle pause catches a file still being written.
      sleep 1
      if diff -r --brief -- "$dir" "$reference" >/dev/null 2>&1; then
        ok "$message: $dir holds exactly $(find "$reference" -type f | wc -l | tr -d ' ') file(s)"
        return 0
      fi
    fi
    sleep 0.5
  done
  bad "$message — $dir never matched $reference within ${timeout}s"
  return 1
}

# ── scenarios ───────────────────────────────────────────────────────────────

# Creates share `name` on `owner` over `root`, printing nothing; fills SHARE_ID.
create_share() { # peer name root
  local peer=$1 name=$2 root=$3
  api_call "$peer" POST /api/shareCreate \
    "{\"name\":\"$name\",\"rootPath\":\"$root\"}"
  if [ "$HTTP_STATUS" != "200" ]; then
    bad "share $name could not be created on peer $peer (HTTP $HTTP_STATUS: ${HTTP_BODY:0:300})"
    return 1
  fi
  SHARE_ID=$(jget "$HTTP_BODY" id)
  if [ -z "$SHARE_ID" ]; then
    bad "share $name was created without an id"
    return 1
  fi
  ok "peer $peer created share $name: $SHARE_ID"
}

# Mints an invite on `peer` for SHARE_ID; fills INVITE.
create_invite() { # peer [constraints-json]
  local peer=$1 constraints=${2:-}
  local body="{\"spaceId\":\"$SHARE_ID\",\"linkTtlSecs\":86400"
  if [ -n "$constraints" ]; then
    body="$body,\"constraints\":$constraints"
  fi
  body="$body}"
  api_call "$peer" POST /api/invites/create "$body"
  if [ "$HTTP_STATUS" != "200" ]; then
    bad "peer $peer could not mint an invite (HTTP $HTTP_STATUS: ${HTTP_BODY:0:300})"
    return 1
  fi
  INVITE=$(jget "$HTTP_BODY" invite)
  if [ -z "$INVITE" ]; then
    bad "peer $peer returned an invite without a token"
    return 1
  fi
  ok "peer $peer minted an invite for $SHARE_ID"
}

# Redeems INVITE (or the explicit string) on `peer` into `root`.
redeem_invite() { # peer root [invite]
  local peer=$1 root=$2 invite=${3:-$INVITE}
  api_call "$peer" POST /api/invites/redeem \
    "{\"invite\":\"$invite\",\"rootPath\":\"$root\"}"
  if [ "$HTTP_STATUS" != "200" ]; then
    bad "peer $peer could not redeem the invite (HTTP $HTTP_STATUS: ${HTTP_BODY:0:400})"
    return 1
  fi
  REDEEM_CAPABILITY=$(jget "$HTTP_BODY" capability)
  ok "peer $peer redeemed the invite into $root"
}

scenario_transitivity() {
  say ""
  say "scenario transitivity (A owns, B joins read-only, B re-shares)"
  local expected=$ROOT/expected/transitivity
  random_file "$expected/seed.bin" 4096
  cp -- "$expected/seed.bin" "$ROOT/peers/a/mirror/seed.bin"

  create_share a e2e-transitivity "$ROOT/peers/a/mirror" || return 1
  local share_id=$SHARE_ID

  create_invite a || return 1
  redeem_invite b "$ROOT/peers/b/mirror" || return 1
  expect_eq "B joined with the invite's capability" Read "${REDEEM_CAPABILITY:-}" || return 1
  expect_file_matches "B mirrors seed.bin from A" "$ROOT/peers/b/mirror/seed.bin" "$expected/seed.bin" || return 1

  api_call b GET /api/sharesList
  expect_status "B lists the joined space" 200 || return 1
  expect_eq "B's listed capability for the space" Read "$(share_capability "$HTTP_BODY" "$share_id")" || return 1

  # AUTH-015: re-share by a read-only joiner. Both outcomes are pinned; what
  # must never happen is a capability above B's own Read.
  api_call b POST /api/invites/create "{\"spaceId\":\"$share_id\",\"linkTtlSecs\":86400}"
  local reshare_status=$HTTP_STATUS
  if [ "$reshare_status" = "200" ]; then
    ok "B may re-share the space (AUTH-015: allowed, status 200)"
    api_call b GET /api/tickets/issued
    expect_status "B lists its issued tickets" 200 || return 1
    expect_eq "B's re-share ticket mode stays at the ceiling" Read \
      "$(ticket_mode "$HTTP_BODY" "$share_id")" || return 1
  elif [ "$reshare_status" -ge 400 ] 2>/dev/null && [ "$reshare_status" -lt 500 ]; then
    ok "B is refused a re-share (AUTH-015: status $reshare_status), so no capability leaves A"
  else
    bad "B's re-share answered neither 200 nor a 4xx refusal (HTTP $reshare_status: ${HTTP_BODY:0:300})"
    return 1
  fi

  expect_tree_matches "B's mirror holds exactly the shared tree" "$ROOT/peers/b/mirror" "$expected" || return 1
  return 0
}

scenario_swarm() {
  say ""
  say "scenario swarm (A publishes, B mirrors, C joins both and downloads)"
  local expected=$ROOT/expected/swarm
  random_file "$expected/seed.bin" 4096
  random_file "$expected/swarm.bin" $((1024 * 1024))
  cp -- "$expected/seed.bin" "$ROOT/peers/a/mirror/seed.bin"

  create_share a e2e-swarm "$ROOT/peers/a/mirror" || return 1
  local share_id=$SHARE_ID

  # B joins first and consumes A's single-use invite; C's invite therefore
  # declares a consumer ceiling of two (AUTH-019).
  create_invite a || return 1
  redeem_invite b "$ROOT/peers/b/mirror" || return 1
  expect_file_matches "B mirrors seed.bin from A" "$ROOT/peers/b/mirror/seed.bin" "$expected/seed.bin" || return 1

  create_invite a '[{"type":"max_uses","max":2}]' || return 1
  redeem_invite c "$ROOT/peers/c/mirror" || return 1
  expect_eq "C joined with Read through A" Read "${REDEEM_CAPABILITY:-}" || return 1
  expect_file_matches "C mirrors seed.bin from A" "$ROOT/peers/c/mirror/seed.bin" "$expected/seed.bin" || return 1

  # C redeems B's re-share so its provider registry resolves both holders.
  api_call b POST /api/invites/create "{\"spaceId\":\"$share_id\",\"linkTtlSecs\":86400}"
  if [ "$HTTP_STATUS" != "200" ]; then
    bad "B could not re-share for C (HTTP $HTTP_STATUS: ${HTTP_BODY:0:300})"
    return 1
  fi
  local reshare
  reshare=$(jget "$HTTP_BODY" invite)
  redeem_invite c "$ROOT/peers/c/mirror" "$reshare" || return 1

  # Publish after C joined: the bytes cannot have been staged locally.
  cp -- "$expected/swarm.bin" "$ROOT/peers/a/mirror/swarm.bin"
  expect_file_matches "B mirrors swarm.bin from A" "$ROOT/peers/b/mirror/swarm.bin" "$expected/swarm.bin" || return 1
  expect_file_matches "C downloads swarm.bin through the share stack" \
    "$ROOT/peers/c/mirror/swarm.bin" "$expected/swarm.bin" || return 1
  expect_tree_matches "C's mirror holds exactly the two shared files" "$ROOT/peers/c/mirror" "$expected" || return 1

  api_call c GET "/api/contentProviders?spaceId=$share_id"
  expect_status "C reports its provider registry" 200 || return 1
  expect_eq "C resolves both holders as providers" 2 \
    "$(jget "$HTTP_BODY" 0.unique_providers)" || {
    bad "provider registry snapshot: ${HTTP_BODY:0:300}"
    return 1
  }
  expect_at_least "C's registry carries an entry per file and provider" 4 \
    "$(jget "$HTTP_BODY" 0.total_provider_entries)" || return 1
  return 0
}

# ── C2: idle node with N spaces, each owned by a distinct peer ──────────────

# Owner peers in the C2 configuration. The #391 table bounds N at 50, and the
# shape is one distinct peer per space, so the run needs one owner per space
# plus the node under test.
C2_OWNER_PEERS=${C2_OWNER_PEERS:-50}

# Peak RSS the C2 configuration may reach (KiB) — the #391 C2 row.
C2_PEAK_BUDGET_KIB=${C2_PEAK_BUDGET_KIB:-$((128 * 1024))}

# Growth per joined space the C2 configuration may add (KiB).
C2_PER_SPACE_BUDGET_KIB=${C2_PER_SPACE_BUDGET_KIB:-1024}

# VmRSS of a live process in KiB; empty when the process is gone.
proc_rss_kib() { # pid
  local pid=${1:-}
  if [ -z "$pid" ] || [ ! -r "/proc/$pid/status" ]; then
    return 1
  fi
  awk '/^VmRSS:/ { print $2; found = 1 } END { exit found ? 0 : 1 }' "/proc/$pid/status"
}

# VmHWM (peak RSS) of a live process in KiB; empty when the process is gone.
proc_hwm_kib() { # pid
  local pid=${1:-}
  if [ -z "$pid" ] || [ ! -r "/proc/$pid/status" ]; then
    return 1
  fi
  awk '/^VmHWM:/ { print $2; found = 1 } END { exit found ? 0 : 1 }' "/proc/$pid/status"
}

# C2: the node under test joins one space per owner peer, then idles while its
# RSS is sampled from /proc/<pid>/status.
#
# The node under test is peer a. Every other peer owns exactly one space, so
# the configuration has N distinct peers rather than N spaces behind one node —
# the shape the owner settled, and the one that creates a peer, trust and
# provider record per remote node.
scenario_c2() {
  say ""
  say "scenario c2 (idle node, $C2_OWNER_PEERS spaces from $C2_OWNER_PEERS distinct peers)"

  local under_test=a
  local under_test_pid
  under_test_pid=$(peer_col "$under_test" 2)
  if [ -z "$under_test_pid" ]; then
    bad "the node under test ($under_test) is not in the run"
    return 1
  fi

  local -a owners=()
  local i name
  for ((i = 1; i <= C2_OWNER_PEERS; i++)); do
    name=$(peer_label "$i")
    if [ -z "$(peer_col "$name" 2)" ]; then
      bad "owner peer $name is not in the run ($C2_OWNER_PEERS owners requested, run has fewer peers)"
      return 1
    fi
    owners+=("$name")
  done

  # A space per owner, each over that owner's own mirror root.
  local -a spaces=()
  for name in "${owners[@]}"; do
    create_share "$name" "c2-$name" "$ROOT/peers/$name/mirror" || return 1
    spaces+=("$SHARE_ID")
  done

  # The baseline is taken once every peer answers and before any join: startup
  # allocation is not the configuration's cost.
  local baseline
  baseline=$(proc_rss_kib "$under_test_pid") || {
    bad "could not read the baseline RSS of $under_test (pid $under_test_pid)"
    return 1
  }
  say "  baseline: $under_test pid $under_test_pid at ${baseline} KiB"

  local started=$SECONDS joined=0
  for i in "${!owners[@]}"; do
    name=${owners[$i]}
    SHARE_ID=${spaces[$i]}
    create_invite "$name" '[{"type":"max_uses","max":2}]' || return 1
    redeem_invite "$under_test" "$ROOT/peers/$under_test/mirror/$name" || return 1
    joined=$((joined + 1))
  done
  say "  joined $joined space(s) in $((SECONDS - started))s"

  # Idle: let the sync loops settle, then sample the node under test.
  local settle=${C2_SETTLE_SECS:-10}
  sleep "$settle"

  local after peak growth per_space
  after=$(proc_rss_kib "$under_test_pid") || {
    bad "could not read the RSS of $under_test after the joins"
    return 1
  }
  peak=$(proc_hwm_kib "$under_test_pid") || peak=$after
  growth=$((after - baseline))
  if [ "$growth" -lt 0 ]; then
    growth=0
  fi
  per_space=$((growth / (joined > 0 ? joined : 1)))

  say "  after $joined joins: ${after} KiB RSS, ${peak} KiB peak, ${growth} KiB growth, ${per_space} KiB/space"
  say "  projected at $C2_OWNER_PEERS spaces: $((baseline + per_space * C2_OWNER_PEERS)) KiB"

  expect_eq "C2 joined one space per owner peer" "$C2_OWNER_PEERS" "$joined" || return 1
  if [ "$peak" -gt "$C2_PEAK_BUDGET_KIB" ]; then
    bad "C2 peak ${peak} KiB exceeds the ${C2_PEAK_BUDGET_KIB} KiB budget"
    return 1
  fi
  ok "C2 peak ${peak} KiB is inside the ${C2_PEAK_BUDGET_KIB} KiB budget"
  if [ "$per_space" -gt "$C2_PER_SPACE_BUDGET_KIB" ]; then
    bad "C2 per-space growth ${per_space} KiB exceeds the ${C2_PER_SPACE_BUDGET_KIB} KiB budget"
    return 1
  fi
  ok "C2 per-space growth ${per_space} KiB is inside the ${C2_PER_SPACE_BUDGET_KIB} KiB budget"
  return 0
}

scenario_required_peers() { # scenario -> peer count
  case $1 in
  transitivity) printf '2' ;;
  swarm) printf '3' ;;
  # C2 is sized by the configuration it measures: 50 owner peers plus the node
  # under test, which is peer a.
  c2) printf '%s' "$((C2_OWNER_PEERS + 1))" ;;
  *) printf '3' ;;
  esac
}

run_scenarios() { # scenario...
  local scenario failures=0
  local -a summary=()
  for scenario in "$@"; do
    CHECKS_PASSED=0
    CHECKS_FAILED=0
    if "scenario_$scenario"; then
      summary+=("$scenario PASS ($CHECKS_PASSED checks)")
    else
      failures=$((failures + 1))
      summary+=("$scenario FAIL ($CHECKS_PASSED passed, $CHECKS_FAILED failed)")
    fi
  done
  say ""
  local line
  for line in "${summary[@]}"; do
    say "summary: $line"
  done
  if [ "$failures" -ne 0 ]; then
    return 1
  fi
  return 0
}

cmd_run() {
  local scenario=$1
  local -a scenarios=()
  case $scenario in
  transitivity | swarm | c2) scenarios=("$scenario") ;;
  all) scenarios=(transitivity swarm) ;;
  *) die "unknown scenario '$scenario' (expected transitivity, swarm, c2 or all)" ;;
  esac

  # Size the run to what the scenarios need unless the caller pinned --peers.
  local required=0 candidate
  for candidate in "${scenarios[@]}"; do
    local needed
    needed=$(scenario_required_peers "$candidate")
    if [ "$needed" -gt "$required" ]; then
      required=$needed
    fi
  done
  if [ "$PEERS_EXPLICIT" -eq 1 ]; then
    if [ "$PEER_COUNT" -lt "$required" ]; then
      die "$scenario needs at least $required peers, --peers $PEER_COUNT given"
    fi
  else
    PEER_COUNT=$required
  fi

  local started=$SECONDS
  cmd_up
  trap 'teardown || true' EXIT
  trap 'exit 130' INT TERM

  local rc=0
  if ! run_scenarios "${scenarios[@]}"; then
    rc=1
  fi
  say ""
  say "elapsed: $((SECONDS - started))s"
  teardown || rc=1
  trap - EXIT
  exit "$rc"
}

# ── argument parsing ────────────────────────────────────────────────────────

main() {
  if [ $# -eq 0 ]; then
    usage
  fi
  local command=$1
  shift

  local -a positional=()
  while [ $# -gt 0 ]; do
    case $1 in
    --peers)
      [ $# -ge 2 ] || die "--peers needs a value"
      PEER_COUNT=$2
      PEERS_EXPLICIT=1
      shift 2
      ;;
    --peers=*)
      PEER_COUNT=${1#--peers=}
      PEERS_EXPLICIT=1
      shift
      ;;
    --keep)
      KEEP_ROOT=1
      shift
      ;;
    -h | --help)
      usage
      ;;
    *)
      positional+=("$1")
      shift
      ;;
    esac
  done

  case $PEER_COUNT in
  '' | *[!0-9]*) die "--peers must be a positive integer, got '$PEER_COUNT'" ;;
  esac
  if [ "$PEER_COUNT" -lt 1 ]; then
    die "--peers must be at least 1"
  fi

  command -v curl >/dev/null || die "curl is required"
  command -v node >/dev/null || die "node is required (JSON and port helpers)"

  case $command in
  up) cmd_up ;;
  down) cmd_down ;;
  status) cmd_status ;;
  run)
    [ "${#positional[@]}" -eq 1 ] || die "run needs exactly one scenario (transitivity, swarm, c2 or all)"
    cmd_run "${positional[0]}"
    ;;
  *)
    usage
    ;;
  esac
}

main "$@"
