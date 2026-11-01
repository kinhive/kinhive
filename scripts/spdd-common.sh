#!/bin/sh
# scripts/spdd-common.sh
#
# Shared helpers for the SPDD tooling. Sourced (POSIX-sh compatible) by
# scripts/spdd-archive.sh.
#
# Story cards are GitHub issues: the state parser, the badge map and the
# allowed-state set that served the file-based dashboard are gone with it.

# Emit the relative path from directory $1 to path $2 (both repo-relative or
# absolute). Uses coreutils realpath; lexical only (no existence required).
spdd_relpath() {
    realpath -m --relative-to="$1" "$2" 2>/dev/null
}
