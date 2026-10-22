#!/bin/sh
# scripts/spdd-common.sh
#
# Single source of truth for SPDD state names, their dashboard badges, and the
# shared cell/relpath helpers. Sourced (POSIX-sh compatible) by:
#   scripts/hooks/story-status-check.sh           (sh)
#   scripts/generate-requirements-dashboard.sh    (bash)
#   scripts/spdd-archive.sh                       (bash)
#
# Do NOT re-declare these values elsewhere. Add a new State value here only —
# the hook and the generator both consume SPDD_ALLOWED_STATES and
# spdd_badge_for_state, so they cannot drift apart.

# Canonical state set, pipe-separated so callers can drop it straight into an
# anchored grep -E "^(...)" regex. Case-sensitive; no trailing prose allowed.
SPDD_ALLOWED_STATES='Draft|Defined|In Progress|Partial|Implemented|Done|Blocked|Deferred'

# True (exit 0) when $1 is a canonical State value (trailing whitespace OK).
spdd_state_is_valid() {
    printf '%s' "$1" | grep -qE "^(${SPDD_ALLOWED_STATES})[[:space:]]*$"
}

# Emit the base dashboard badge for a canonical State value. Prints nothing and
# returns non-zero for an unknown state.
spdd_badge_for_state() {
    case "$1" in
        Done|Implemented)    printf '✅' ;;
        Partial|'In Progress') printf '🔶' ;;
        Defined)             printf '📐' ;;
        Draft)               printf '📝' ;;
        Blocked)             printf '🚫' ;;
        Deferred)            printf '📐' ;;
        *)                   return 1 ;;
    esac
}

# True when a State value is the Deferred state (rendered with a ⏸️ prefix).
spdd_state_is_deferred() {
    [ "$1" = 'Deferred' ]
}

# Emit a markdown link cell: [<label>](<target>). <target> must already be
# relative to the generated document. <label> defaults to the target's first H1
# title, falling back to its basename.
spdd_cell_link() {
    _spdd_target="$1"
    _spdd_label="${2:-}"
    if [ -z "$_spdd_label" ]; then
        _spdd_label="$(grep -m1 '^# ' "$_spdd_target" 2>/dev/null | sed 's/^# //')"
        _spdd_label="${_spdd_label:-$(basename "$_spdd_target")}"
    fi
    printf '[%s](%s)' "$_spdd_label" "$_spdd_target"
}

# Emit the relative path from directory $1 to path $2 (both repo-relative or
# absolute). Uses coreutils realpath; lexical only (no existence required).
spdd_relpath() {
    realpath -m --relative-to="$1" "$2" 2>/dev/null
}
