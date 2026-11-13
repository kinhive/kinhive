#!/usr/bin/env bash
# Stand-in for `df -Pk <path>` that reports one directory tree as a small
# filesystem, so the release test can put a backup directory somewhere too small
# for the data volume without needing root to mount a filesystem.
#
# The reported Available column is KINHIVE_TEST_DF_LIMIT_KIB minus what the tree
# already holds, so the number falls as archives accumulate — the same way a real
# filesystem behaves, which is what makes the retention rule's pruning
# load-bearing in the test. The filesystem source and mount point come from the
# real df, so the release helper's message names the filesystem the backup would
# really land on. Every other path is answered by the real df.
#
#   KINHIVE_TEST_DF_LIMIT_DIR   directory that reports the limit
#   KINHIVE_TEST_DF_LIMIT_KIB   total size to report for it, in 1024-byte blocks
set -uo pipefail

limit_dir="${KINHIVE_TEST_DF_LIMIT_DIR:-}"
limit_kib="${KINHIVE_TEST_DF_LIMIT_KIB:-}"

self_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
real_path=$(printf '%s\n' "${PATH//:/$'\n'}" | grep -vx "$self_dir" | paste -sd: -)
real_df=$(PATH="$real_path" command -v df) || {
    printf 'df-shim: no df on PATH outside %s\n' "$self_dir" >&2
    exit 127
}

if [ -z "$limit_dir" ] || [ -z "$limit_kib" ]; then
    exec "$real_df" "$@"
fi

path="${!#}"
case "$path" in
    "$limit_dir" | "$limit_dir"/*) ;;
    *) exec "$real_df" "$@" ;;
esac

out=$("$real_df" "$@") || exit $?
used_kib=$(du -sk "$limit_dir" 2>/dev/null | cut -f1)
used_kib="${used_kib:-0}"
avail=$((limit_kib - used_kib))
[ "$avail" -ge 0 ] || avail=0
printf '%s\n' "$out" | awk -v avail="$avail" '
    NR == 1 { print; next }
    NR == 2 { $4 = avail; print; next }
    { print }
'
