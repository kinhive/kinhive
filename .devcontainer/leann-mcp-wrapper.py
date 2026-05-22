#!/usr/bin/env python3
"""Wrapper for leann_mcp that handles resources/list and prompts/list.

Upstream leann_mcp (packages/leann-core/src/leann/mcp.py) only handles
`initialize`, `tools/list`, and `tools/call`. opencode probes every MCP
server for `resources/list` and `prompts/list` during discovery; with no
handler the request hangs until the 60s `-32001` timeout fires, which
shows up as toast errors in the TUI.

This proxy:
  * Intercepts `resources/list` and `prompts/list`, replying with an
    empty array immediately.
  * Forwards every other request line to a real `leann_mcp` subprocess
    and pipes its response back unchanged.
  * Passes notifications (id=null) through without waiting for a reply.

Remove this wrapper once upstream LEANN ships these handlers.
"""
import json
import subprocess
import sys

# JSON-RPC method -> result key for the empty-list response.
EMPTY_LIST_METHODS = {
    "resources/list": "resources",
    "prompts/list": "prompts",
    "resources/templates/list": "resourceTemplates",
}


def main() -> None:
    proc = subprocess.Popen(
        ["leann_mcp"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=sys.stderr,  # surface leann errors directly
        text=True,
        bufsize=1,
    )
    assert proc.stdin is not None and proc.stdout is not None

    try:
        for line in sys.stdin:
            stripped = line.strip()
            if not stripped:
                continue

            try:
                request = json.loads(stripped)
            except json.JSONDecodeError:
                # Forward malformed input; let upstream decide.
                proc.stdin.write(line)
                proc.stdin.flush()
                continue

            method = request.get("method")

            if method in EMPTY_LIST_METHODS:
                response = {
                    "jsonrpc": "2.0",
                    "id": request.get("id"),
                    "result": {EMPTY_LIST_METHODS[method]: []},
                }
                sys.stdout.write(json.dumps(response) + "\n")
                sys.stdout.flush()
                continue

            # Forward to real leann_mcp.
            proc.stdin.write(line if line.endswith("\n") else line + "\n")
            proc.stdin.flush()

            # Notifications (no id) get no response.
            if request.get("id") is None:
                continue

            response_line = proc.stdout.readline()
            if not response_line:
                break
            sys.stdout.write(response_line)
            sys.stdout.flush()
    finally:
        try:
            proc.stdin.close()
        except Exception:
            pass
        try:
            proc.wait(timeout=2)
        except subprocess.TimeoutExpired:
            proc.kill()


if __name__ == "__main__":
    main()
