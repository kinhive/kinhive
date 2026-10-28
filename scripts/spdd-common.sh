#!/bin/sh
# scripts/spdd-common.sh
#
# Single source of truth for SPDD state names, their dashboard badges, the
# story Status parser, and the shared cell/relpath helpers. Sourced
# (POSIX-sh compatible) by:
#   scripts/hooks/story-status-check.sh           (sh)
#   scripts/generate-requirements-dashboard.sh    (bash)
#   scripts/spdd-archive.sh                       (bash)
#
# Do NOT re-declare these values elsewhere. Add a new State value here only —
# the hook and the generator both consume SPDD_ALLOWED_STATES and
# spdd_badge_for_state, so they cannot drift apart.
#
# Every process costs time (0.3-1 ms each in the devcontainer), and these
# scripts run once per story on every commit that touches requirements/. So
# the helpers use shell builtins, and spdd_status_dump reads all stories with
# one awk call instead of a grep/sed pipeline per field.

# Canonical state set, pipe-separated so callers can drop it straight into an
# anchored grep -E "^(...)" regex. Case-sensitive; no trailing prose allowed.
SPDD_ALLOWED_STATES='Draft|Defined|In Progress|Partial|Implemented|Done|Blocked|Deferred'

# Field separator of spdd_status_dump records (ASCII unit separator, never in
# story text); the sourcing scripts split records with IFS="$SPDD_US".
# shellcheck disable=SC2034
SPDD_US="$(printf '\037')"

# True (exit 0) when $1 is a canonical State value (trailing whitespace OK).
# Same result as: printf '%s' "$1" | grep -qE "^(${SPDD_ALLOWED_STATES})[[:space:]]*$"
spdd_state_is_valid() {
    _spdd_v="$1"
    while :; do
        case "$_spdd_v" in
            *[[:space:]]) _spdd_v="${_spdd_v%?}" ;;
            *) break ;;
        esac
    done
    case "$_spdd_v" in '' | *'|'*) return 1 ;; esac
    case "|$SPDD_ALLOWED_STATES|" in *"|$_spdd_v|"*) return 0 ;; esac
    return 1
}

# Set REPLY to the base dashboard badge for a canonical State value. Sets REPLY
# empty and returns non-zero for an unknown state.
spdd_badge_reply() {
    case "$1" in
        Done)                REPLY='✅' ;;
        Implemented)         REPLY='🟡' ;;
        Partial|'In Progress') REPLY='🔶' ;;
        Defined)             REPLY='📐' ;;
        Draft)               REPLY='📝' ;;
        Blocked)             REPLY='🚫' ;;
        Deferred)            REPLY='📐' ;;
        *)                   REPLY=''; return 1 ;;
    esac
}

# Emit the base dashboard badge for a canonical State value. Prints nothing and
# returns non-zero for an unknown state.
spdd_badge_for_state() {
    spdd_badge_reply "$1" || return 1
    printf '%s' "$REPLY"
}

# True when a State value is the Deferred state (rendered with a ⏸️ prefix).
spdd_state_is_deferred() {
    [ "$1" = 'Deferred' ]
}

# The one story parser. Each field gives what the grep/sed pipeline in its
# comment gives, so the callers keep their behavior:
#   title      first line starting "# ", minus a leading "# User Story <n>: "
#              (grep -m1 '^# ' | sed 's/^# User Story [0-9]*: //')
#   status     1 when a line starts with "## Status" (grep -q '^## Status')
#   state      first line containing "State:" in the Status section, with
#              everything up to the last "State: " removed
#              (sed -n '/^## Status/,/^## [^S]/p' | grep -m1 'State:' | sed 's/.*State: //')
#   readiness  the same for "Readiness:"
#   archived, superseded_by  the same for "archived:" and "superseded-by:" in
#              the /^## Archive/,/^## [^A]/ section
#   spec       with --spec only (0 otherwise): 1 when a "Spec: <path>" line
#              (any case) or a specs/*.md link exists, i.e. when
#              spdd-archive.sh story_spec_link prints a path
# Each has_* field is 1 when its grep found a line, even if the value is empty.
SPDD_STATUS_AWK='
function after_last(s, key,    pos, i) {
    pos = 0
    while ((i = index(substr(s, pos + 1), key)) > 0) pos += i + length(key) - 1
    return pos ? substr(s, pos + 1) : s
}
function h1_title(s,    j) {
    if (substr(s, 1, 13) != "# User Story ") return s
    j = 14
    while (substr(s, j, 1) ~ /^[0-9]$/) j++
    return substr(s, j, 2) == ": " ? substr(s, j + 2) : s
}
function heading_not(s, c) {
    return substr(s, 1, 3) == "## " && length(s) > 3 && substr(s, 4, 1) != c
}
BEGIN {
    US = sprintf("%c", 31)
    for (a = 1; a < ARGC; a++) {
        f = ARGV[a]
        h1 = 0; title = ""; st = 0; hs = 0; state = ""; hr = 0; ready = ""
        ha = 0; arch = ""; hp = 0; sup = ""; spec = 0; ins = 0; ina = 0
        while ((getline line < f) > 0) {
            if (!h1 && substr(line, 1, 2) == "# ") { h1 = 1; title = h1_title(line) }
            if (ins) { inblock = 1; if (heading_not(line, "S")) ins = 0 }
            else if (substr(line, 1, 9) == "## Status") { st = 1; ins = 1; inblock = 1 }
            else inblock = 0
            if (inblock) {
                if (!hs && index(line, "State:")) { hs = 1; state = after_last(line, "State: ") }
                if (!hr && index(line, "Readiness:")) { hr = 1; ready = after_last(line, "Readiness: ") }
            }
            if (ina) { inblock = 1; if (heading_not(line, "A")) ina = 0 }
            else if (substr(line, 1, 10) == "## Archive") { ina = 1; inblock = 1 }
            else inblock = 0
            if (inblock) {
                if (!ha && index(line, "archived:")) { ha = 1; arch = after_last(line, "archived: ") }
                if (!hp && index(line, "superseded-by:")) { hp = 1; sup = after_last(line, "superseded-by: ") }
            }
            if (want_spec && !spec) {
                if (index(line, "specs/") && line ~ /\]\([^)]*specs\/[^)]+\.md[^)]*\)/) spec = 1
                else if (line ~ /^[-*]?[[:space:]]*[sS][pP][eE][cC]:/ &&
                         tolower(line) ~ /^[-*]?[[:space:]]*spec:[[:space:]]+[^[:space:]]/) spec = 1
            }
        }
        close(f)
        print f US h1 US title US st US hs US state US hr US ready US arch US sup US spec
    }
    exit
}'

# spdd_status_dump [--spec] <file>... -> one line per file, fields separated by SPDD_US:
#   file has_h1 title has_status has_state state has_readiness readiness archived superseded_by has_spec
# Read a line with: IFS="$SPDD_US" read -r f has_h1 title has_status has_state state ...
spdd_status_dump() {
    _spdd_want_spec=0
    if [ "${1:-}" = "--spec" ]; then _spdd_want_spec=1; shift; fi
    [ $# -gt 0 ] || return 0
    awk -v BINMODE=3 -v want_spec="$_spdd_want_spec" "$SPDD_STATUS_AWK" "$@"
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
