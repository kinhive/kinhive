#!/usr/bin/env bash
# scripts/generate-requirements-dashboard.sh
#
# Regenerate requirements/README.md from the Status sections in each story file,
# plus an Archived section from stories moved to spdd/archive/.
# Called from the pre-commit hook when requirements/ files are staged.
#
# State names, badges, link cells and the story parser (spdd_status_dump) come
# from scripts/spdd-common.sh (single source shared with
# scripts/hooks/story-status-check.sh). All stories are read with one awk call,
# ignored stories found with one git call and link targets computed with one
# realpath call, so the run time does not grow with a process per story.
#
# Can also be run manually: bash scripts/generate-requirements-dashboard.sh

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

. "$SCRIPT_DIR/spdd-common.sh"

REQ_DIR="requirements"
OUTPUT="$REQ_DIR/README.md"
# Build in a per-process temp file and rename into place at the end: the
# truncate-then-append writes are not atomic, so concurrent runs (pre-commit
# hook + a manual run) interleave and duplicate whole sections of the output.
TMP_OUTPUT="$OUTPUT.tmp.$$.md"
trap 'rm -f "$TMP_OUTPUT"' EXIT

# Relative link target from requirements/README.md to a repo-relative path.
rel_to_readme() {
    spdd_relpath "$REQ_DIR" "$1" 2>/dev/null || printf '%s' "$1"
}

# rel_to_readme for every argument, in order, into the REL_PATHS array: one
# realpath call, or rel_to_readme per path where that call does not give one
# result per path (no GNU realpath, or an argument realpath would read as an option).
rel_to_readme_all() {
    REL_PATHS=()
    [ $# -gt 0 ] || return 0
    local p batch=1
    for p in "$@"; do
        case "$p" in -*) batch=0 ;; esac
    done
    if [ "$batch" = 1 ]; then
        while IFS= read -r -d '' p; do
            REL_PATHS+=("$p")
        done < <(realpath -m -z --relative-to="$REQ_DIR" "$@" 2>/dev/null)
        [ "${#REL_PATHS[@]}" -eq $# ] && return 0
        REL_PATHS=()
    fi
    for p in "$@"; do
        REL_PATHS+=("$(rel_to_readme "$p")")
    done
}

# Set REPLY to the story number in basename $1, or empty when it has none:
# what `sed -n 's/\[User-story-\([0-9]*\)\].*/\1/p'` prints for it.
STORY_NUM_RE='\[User-story-([0-9]*)\]'
story_num_reply() {
    REPLY=""
    if [[ $1 =~ $STORY_NUM_RE ]]; then
        REPLY="${1%%"${BASH_REMATCH[0]}"*}${BASH_REMATCH[1]}"
    fi
}

# Set REPLY to the markdown link cell for target $1 and label $2 (spdd_cell_link
# without a subshell; spdd_cell_link itself when the label is empty).
cell_link_reply() {
    if [ -n "$2" ]; then
        printf -v REPLY '[%s](%s)' "$2" "$1"
    else
        REPLY="$(spdd_cell_link "$1" "")"
    fi
}

# Set REPLY to what `basename "$1"` prints.
basename_reply() {
    local p="$1"
    while [ "${#p}" -gt 1 ] && [ "${p%/}" != "$p" ]; do
        p="${p%/}"
    done
    case "$p" in
        /) REPLY="/" ;;
        *) REPLY="${p##*/}" ;;
    esac
}

# ── Active stories ──────────────────────────────────────────────────────────

declare -a ROWS=()
active_count=0
awaiting_count=0

declare -a STORY_FILES=()
for f in "$REQ_DIR"/\[User-story-*\]*.md; do
    if [ -f "$f" ]; then
        STORY_FILES+=("$f")
    fi
done

# Skip git-ignored stories (e.g. local drafts kept via .git/info/exclude).
# The dashboard is committed, so such a link would exist on one machine only.
IGNORED=$'\n'
if [ "${#STORY_FILES[@]}" -gt 0 ]; then
    while IFS= read -r -d '' f; do
        IGNORED+="$f"$'\n'
    done < <(printf '%s\0' "${STORY_FILES[@]}" | git check-ignore -z --stdin || true)
fi

dump=""
if [ "${#STORY_FILES[@]}" -gt 0 ]; then
    dump="$(spdd_status_dump "${STORY_FILES[@]}")"
    rel_to_readme_all "${STORY_FILES[@]}"
fi

i=-1
while IFS="$SPDD_US" read -r f has_h1 title _has_status _has_state state has_readiness readiness _rest; do
    [ -n "$f" ] || continue
    i=$((i + 1))
    case "$IGNORED" in *$'\n'"$f"$'\n'*) continue ;; esac

    basename_reply "$f"
    story_num_reply "$REPLY"
    num="$REPLY"
    [ -z "$num" ] && continue

    # A story without an H1 or without a Readiness: line stops the run with
    # status 1 (the grep that read it failed under set -e / pipefail).
    [ "$has_h1" = 1 ] || exit 1
    [ "$has_readiness" = 1 ] || exit 1
    if [ -z "$readiness" ]; then
        echo "[dashboard] ERROR: $f is missing a 'Readiness:' line in ## Status." >&2
        exit 1
    fi
    deferred=""

    # Single-sourced badge from scripts/spdd-common.sh. The story-status-check
    # hook enforces the same SPDD_ALLOWED_STATES set, so they cannot drift apart.
    spdd_badge_reply "$state" || {
        echo "[dashboard] ERROR: $f has unrecognized State: '$state'" >&2
        exit 1
    }
    badge="$REPLY"
    if spdd_state_is_deferred "$state"; then
        deferred="⏸️"
    fi
    if [ -z "$deferred" ]; then
        case "$readiness" in
            *[dD][eE][fF][eE][rR][rR][eE][dD]*) deferred="⏸️" ;;
        esac
    fi
    if [ -n "$deferred" ] && [ "$badge" != "✅" ]; then
        badge="${deferred}${badge}"
    fi

    # Badge → sort priority (lower = higher on the list). Deferred combines
    # with other badges, so it is checked first.
    case "$badge" in
        *⏸️*) sort_priority=5 ;;
        *🔶*) sort_priority=1 ;;
        *📐*) sort_priority=2 ;;
        *📝*) sort_priority=3 ;;
        *🚫*) sort_priority=4 ;;
        *🟡*) sort_priority=6 ;;
        *✅*) sort_priority=7 ;;
        *)
            echo "[dashboard] ERROR: unmapped badge '$badge' for $f — update the case below." >&2
            exit 1
            ;;
    esac

    cell_link_reply "${REL_PATHS[$i]}" "$title"
    ROWS+=("${sort_priority}|${num}| $num | $REPLY | $badge |")
    active_count=$((active_count + 1))
    if [ "$state" = "Implemented" ]; then
        awaiting_count=$((awaiting_count + 1))
    fi
done <<< "$dump"

IFS=$'\n' SORTED=($(printf '%s\n' "${ROWS[@]}" | sort -t'|' -k1,1n -k2,2n | sed 's/^[0-9]*|[0-9]*//'))
unset IFS

# ── Archived stories ─────────────────────────────────────────────────────────

declare -a ARCH_ROWS=()
archived_count=0

declare -a ARCH_FILES=()
for f in spdd/archive/*/requirements/*.md; do
    if [ -f "$f" ]; then
        ARCH_FILES+=("$f")
    fi
done

dump=""
if [ "${#ARCH_FILES[@]}" -gt 0 ]; then
    dump="$(spdd_status_dump "${ARCH_FILES[@]}")"
fi

# Rows in file order; link targets for the stories and their existing specs
# are filled in afterwards with one realpath call.
declare -a ARCH_KEY=() ARCH_TITLE=() ARCH_TAIL=() ARCH_SPEC=() ARCH_DATE=() LINK_PATHS=()
while IFS="$SPDD_US" read -r f has_h1 title _has_status _has_state state _has_readiness _readiness archive_date spec_path _rest; do
    [ -n "$f" ] || continue
    basename_reply "$f"
    story_num_reply "$REPLY"
    num="$REPLY"
    [ -z "$num" ] && continue

    [ "$has_h1" = 1 ] || exit 1

    ARCH_KEY+=("${archive_date:-0000-00-00}|${num}| $num | ")
    ARCH_TITLE+=("$title")
    ARCH_TAIL+=(" | $state | ")
    ARCH_SPEC+=("$spec_path")
    LINK_PATHS+=("$f")
    if [ -n "$spec_path" ] && [ -e "$spec_path" ]; then
        LINK_PATHS+=("$spec_path")
    fi
    ARCH_DATE+=("$archive_date")
done <<< "$dump"

if [ "${#ARCH_KEY[@]}" -gt 0 ]; then
    rel_to_readme_all "${LINK_PATHS[@]}"
    j=0
    for i in "${!ARCH_KEY[@]}"; do
        cell_link_reply "${REL_PATHS[$j]}" "${ARCH_TITLE[$i]}"
        story_cell="$REPLY"
        j=$((j + 1))
        spec_path="${ARCH_SPEC[$i]}"
        spec_cell="-"
        if [ -n "$spec_path" ] && [ -e "$spec_path" ]; then
            case "$spec_path" in
                -*) # basename and realpath read it as an option; keep what they make of it.
                    spec_cell=$(spdd_cell_link "$(rel_to_readme "$spec_path")" "$(basename "$spec_path")") ;;
                *)  basename_reply "$spec_path"
                    cell_link_reply "${REL_PATHS[$j]}" "$REPLY"
                    spec_cell="$REPLY" ;;
            esac
            j=$((j + 1))
        fi
        ARCH_ROWS+=("${ARCH_KEY[$i]}${story_cell}${ARCH_TAIL[$i]}${spec_cell} | ${ARCH_DATE[$i]} |")
        archived_count=$((archived_count + 1))
    done
fi

IFS=$'\n' ARCH_SORTED=($(printf '%s\n' "${ARCH_ROWS[@]}" | sort -t'|' -k1,1r -k2,2nr | sed 's/^[^|]*|[0-9]*//'))
unset IFS

# ── Generate README ─────────────────────────────────────────────────────────

cat > "$TMP_OUTPUT" << 'HEADER'
# Requirements Backlog

> Auto-generated by `scripts/generate-requirements-dashboard.sh`.
> Runs on pre-commit when `requirements/` files change.

## Status Legend

| Badge | Meaning                                          |
| ----- | ------------------------------------------------ |
| ✅    | **Done** — verified and closed (evidence in Readiness) |
| 🟡    | **Implemented** — shipped, awaiting verification  |
| 🔶    | **Partial** — some phases done, more remaining   |
| 📐    | **Defined** — specified and ready to implement   |
| 📝    | **Draft** — needs refinement before work starts  |
| 🚫    | **Blocked** — waiting on dependency              |
| ⏸️    | **Deferred** — intentionally postponed (prefix)  |

> ⏸️ combines with other icons: ⏸️📐 = defined but deferred, ⏸️📝 = draft and deferred.

## Story Index

| #   | Story                                          | Status |
| --- | ---------------------------------------------- | ------ |
HEADER

for row in "${SORTED[@]}"; do
    echo "$row" >> "$TMP_OUTPUT"
done

cat >> "$TMP_OUTPUT" << 'ARCHHEADER'

## Archived

| #   | Story | Status | Spec | Archived |
| --- | ----- | ------ | ---- | -------- |
ARCHHEADER

for row in "${ARCH_SORTED[@]}"; do
    echo "$row" >> "$TMP_OUTPUT"
done

echo "" >> "$TMP_OUTPUT"
echo "---" >> "$TMP_OUTPUT"
echo "" >> "$TMP_OUTPUT"
echo "_$active_count active stories · $awaiting_count awaiting verification · $archived_count archived stories · last updated $(date -u '+%Y-%m-%d %H:%M UTC')_" >> "$TMP_OUTPUT"

# The workspace's prettier directly when it is installed: `pnpm exec` adds
# about 0.35 s of pnpm start-up to every dashboard run.
if [ -x node_modules/.bin/prettier ]; then
    node_modules/.bin/prettier --write "$TMP_OUTPUT" >/dev/null
else
    pnpm exec prettier --write "$TMP_OUTPUT" >/dev/null
fi

mv -f "$TMP_OUTPUT" "$OUTPUT"

echo "[dashboard] Regenerated $OUTPUT ($active_count active, $awaiting_count awaiting verification, $archived_count archived)"
