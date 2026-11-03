#!/usr/bin/env bash
# Stand-in for `ss -ulnH sport = :<port>` where iproute2 is not installed: tries
# to bind the UDP port, so a port another process holds reports a line.
port="${*: -1}"
port="${port#:}"
python3 - "$port" <<'PY'
import socket
import sys

sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
try:
    sock.bind(("0.0.0.0", int(sys.argv[1])))
except OSError:
    print("UNCONN 0 0 0.0.0.0:%s 0.0.0.0:*" % sys.argv[1])
    sys.exit(0)
sys.exit(1)
PY
