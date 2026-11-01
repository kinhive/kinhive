#!/usr/bin/env bash
# scripts/spdd-archive.sh
#
# Archive finished SPDD artifacts so spdd/analysis/, spdd/prompt/ and
# spdd/review/ stop growing monotonically. Story cards are GitHub issues and
# need no archiving: closing an issue is the archive.
#
# Subcommands:
#   spdd-archive.sh check [--quiet]
#       List what is archivable (analyses, Canvases, reviews, waiver entries).
#       Always exits 0. `--quiet` prints one summary line (or nothing). Called
#       as a pre-commit nudge by scripts/hooks/advisory-spdd-lint.sh.
#   spdd-archive.sh file <path> [--superseded-by <path>]
#       Archive a single analysis/Canvas/review into spdd/archive/<type>/.
#   spdd-archive.sh waivers [--days N]
#       Archive waiver entries older than N days into
#       spdd/archive/lightweight-waiver-YYYY-MM.md. Idempotent.
#
# Environment:
#   SPDD_ARCHIVE_AFTER_DAYS  cutoff in days (default 30)
#   SPDD_WAIVER_MAX_ROWS     waiver-entry threshold for `check` (default 20)
#
# Every move: git mv, add `archived:` (and `story:`/`superseded-by:` where they
# apply), rewrite relative markdown links and bare repo-path mentions in the
# moved files and every tracked .md that pointed at them, then stage the result
# (review with `git diff --cached`).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

. "$SCRIPT_DIR/spdd-common.sh"

SPDD_ARCHIVE_AFTER_DAYS="${SPDD_ARCHIVE_AFTER_DAYS:-30}"
SPDD_WAIVER_MAX_ROWS="${SPDD_WAIVER_MAX_ROWS:-20}"
WAIVER_DIR="spdd/review/waivers"
ARCHIVE_DIR="spdd/archive"

declare -A OLD_NEW_MAP=()   # old repo-rel path -> new repo-rel path
MOVED_NEW=()                # new repo-rel paths of moved files, in move order
TOUCHED=()                  # files whose links were rewritten

err() { echo "[spdd-archive] error: $*" >&2; }
info() { echo "[spdd-archive] $*"; }

usage() {
    cat <<'EOF'
Usage: spdd-archive.sh <check|file|waivers> [options]

  check [--quiet]                 list archivable artifacts (always exits 0)
  file <path> [--superseded-by <path>]  archive one analysis/Canvas/review
  waivers [--days N]              archive old waiver entries (idempotent)

Environment: SPDD_ARCHIVE_AFTER_DAYS (default 30), SPDD_WAIVER_MAX_ROWS (default 20).
EOF
}

# --- dates -------------------------------------------------------------------

cutoff_date() {
    local days="$1"
    if date -u -d "-${days} days" '+%Y-%m-%d' >/dev/null 2>&1; then
        date -u -d "-${days} days" '+%Y-%m-%d'
    else
        date -u -v-"${days}"d '+%Y-%m-%d'
    fi
}

file_last_commit_date() {
    git log -1 --format=%cs -- "$1" 2>/dev/null || true
}

today() { date -u '+%Y-%m-%d'; }

# Resolve a link target $2 relative to directory $1 to a repo-relative path.
resolve_rel() {
    spdd_relpath '.' "$1/$2" 2>/dev/null || true
}

# --- artifact classification -------------------------------------------------
archive_type_for() {
    case "$1" in
        spdd/analysis/*)    printf 'analysis' ;;
        spdd/prompt/*)      printf 'prompt' ;;
        spdd/review/*)      printf 'review' ;;
        *)                  printf '' ;;
    esac
}

# --- moves, metadata, link rewriting -----------------------------------------

move_file() {
    local old="$1" new="$2"
    mkdir -p "$(dirname "$new")"
    if git ls-files --error-unmatch -- "$old" >/dev/null 2>&1; then
        git mv -- "$old" "$new"
    else
        mv -- "$old" "$new"
    fi
    OLD_NEW_MAP["$old"]="$new"
    MOVED_NEW+=("$new")
    info "moved $old -> $new"
}

append_archive_metadata() {
    local file="$1" date="$2" story="${3:-}" superseded="${4:-}"
    {
        printf '\n## Archive\n\n'
        printf -- '- archived: %s\n' "$date"
        if [ -n "$story" ]; then printf -- '- story: %s\n' "$story"; fi
        if [ -n "$superseded" ]; then printf -- '- superseded-by: %s\n' "$superseded"; fi
    } >> "$file"
}

# Byte-for-byte link rewrite of one file from a tab-separated pairs file
# (old_rel<TAB>new_rel). Rewrites nothing if the pairs file is empty or the
# result is byte-identical.
rewrite_file() {
    local f="$1" pairs_file="$2"
    [ -s "$pairs_file" ] || return 0
    local final_nl=1
    [ -n "$(tail -c1 "$f")" ] && final_nl=0
    local out
    out="$(git rev-parse --git-dir)/spdd-archive.$$"
    awk -v BINMODE=3 -v pairs="$pairs_file" -v final_nl="$final_nl" '
        function reesc(s,   out,i,c){ out=""; for(i=1;i<=length(s);i++){ c=substr(s,i,1); if(c~/[.*+?^${}()|[\]\\]/) out=out "\\" c; else out=out c } return out }
        BEGIN { S=sprintf("%c",1); E=sprintf("%c",2)
                while ((getline line < pairs) > 0) { if(line=="") continue; idx=index(line,"\t"); if(idx>0){ o=substr(line,1,idx-1); n=substr(line,idx+1); oldre[o]=reesc(o); newv[o]=n; keys[k++]=o } }
                # sort longest-first so a longer relative spelling wins over a
                # shorter repo-relative substring (../spdd/x.md before spdd/x.md)
                for(i=0;i<k;i++) for(j=i+1;j<k;j++) if(length(keys[j])>length(keys[i])){ t=keys[i]; keys[i]=keys[j]; keys[j]=t } }
        { out=$0
          for(i=0;i<k;i++) gsub(oldre[keys[i]], S i E, out)
          for(i=0;i<k;i++) gsub(S i E, newv[keys[i]], out)
          if(NR>1) printf "\n"; printf "%s", out }
        END { if(final_nl) printf "\n" }
    ' "$f" > "$out"
    if cmp -s "$out" "$f"; then
        rm -f "$out"
    else
        mv -- "$out" "$f"
    fi
}

build_pairs_for_file() {
    local f="$1" orig_dir="$2" final_dir="$3" pairs_file="$4"
    local T anchor P Pfinal new_rel old new old_rel final_token

    # 1. markdown link targets [x](T) — recompute when this file moved or T moved
    while IFS= read -r T; do
        [ -n "$T" ] || continue
        case "$T" in
            '#'*|'/'*|*'://'*|*' '*) continue ;;
        esac
        anchor=""
        case "$T" in
            *'#'*) anchor="#${T#*#}"; T="${T%%#*}" ;;
        esac
        [ -n "$T" ] || continue
        P="$(resolve_rel "$orig_dir" "$T")"
        [ -n "$P" ] || continue
        Pfinal="$P"
        [ -n "${OLD_NEW_MAP[$P]+x}" ] && Pfinal="${OLD_NEW_MAP[$P]}"
        new_rel="$(spdd_relpath "$final_dir" "$Pfinal" 2>/dev/null || true)"
        [ -n "$new_rel" ] || continue
        final_token="$new_rel$anchor"
        [ "$final_token" != "$T$anchor" ] && printf '%s\t%s\n' "$T$anchor" "$final_token" >> "$pairs_file"
    done < <(grep -oE '\]\([^)]*\)' "$f" 2>/dev/null | sed -E 's/^\]\(//; s/\)$//' || true)

    # 2. bare repo-path mentions of moved files (repo-relative and f-relative spellings)
    for old in "${!OLD_NEW_MAP[@]}"; do
        new="${OLD_NEW_MAP[$old]}"
        old_rel="$(spdd_relpath "$orig_dir" "$old" 2>/dev/null || true)"
        new_rel="$(spdd_relpath "$final_dir" "$new" 2>/dev/null || true)"
        if [ -n "$old_rel" ] && [ -n "$new_rel" ] && [ "$old_rel" != "$new_rel" ]; then
            printf '%s\t%s\n' "$old_rel" "$new_rel" >> "$pairs_file"
        fi
        # Repo-relative spelling for bare prose. rewrite_file protects matches with
        # sentinels before expanding them, so a rewritten path is never re-hit by a
        # shorter pair that is a suffix of it.
        if [ "$old" != "$new" ]; then
            printf '%s\t%s\n' "$old" "$new" >> "$pairs_file"
        fi
    done
}

rewrite_after_moves() {
    local -A seen=()
    local -a files=()
    local old new base f

    for new in "${MOVED_NEW[@]}"; do
        [ -f "$new" ] || continue
        files+=("$new"); seen["$new"]=1
    done

    for old in "${!OLD_NEW_MAP[@]}"; do
        base="$(basename "$old")"
        while IFS= read -r f; do
            [ -n "$f" ] || continue
            [ -n "${seen[$f]+x}" ] && continue
            seen["$f"]=1
            files+=("$f")
        done < <(git grep -l -F -e "$base" -- '*.md' 2>/dev/null || true)
    done

    local pairs_file orig_dir
    pairs_file="$(git rev-parse --git-dir)/spdd-archive-pairs.$$"
    for f in "${files[@]}"; do
        [ -f "$f" ] || continue
        orig_dir="$(dirname "$f")"
        for old in "${!OLD_NEW_MAP[@]}"; do
            [ "${OLD_NEW_MAP[$old]}" = "$f" ] && orig_dir="$(dirname "$old")"
        done
        : > "$pairs_file"
        build_pairs_for_file "$f" "$orig_dir" "$(dirname "$f")" "$pairs_file"
        rewrite_file "$f" "$pairs_file"
        TOUCHED+=("$f")
    done
    rm -f "$pairs_file"
}

stage_result() {
    local f
    for f in "${MOVED_NEW[@]}"; do git add -- "$f" 2>/dev/null || true; done
    for f in "${TOUCHED[@]}"; do git add -- "$f" 2>/dev/null || true; done
    info "staged result; review with: git diff --cached"
}

# --- subcommands -------------------------------------------------------------

cmd_check() {
    local quiet=0
    [ "${1:-}" = "--quiet" ] && { quiet=1; shift; }

    local cutoff
    cutoff="$(cutoff_date "$SPDD_ARCHIVE_AFTER_DAYS")"

    local f d waiver_old=0 review_count=0

    if [ -d "$WAIVER_DIR" ]; then
        local wf wd total_rows=0
        for wf in "$WAIVER_DIR"/*.md; do
            [ -f "$wf" ] || continue
            [ "$(basename "$wf")" = "README.md" ] && continue
            total_rows=$((total_rows + 1))
            wd="$(basename "$wf" | sed -nE 's/^([0-9]{4}-[0-9]{2}-[0-9]{2})-.*/\1/p')"
            if [ -n "$wd" ] && [[ "$wd" < "$cutoff" ]]; then
                waiver_old=$((waiver_old + 1))
            fi
        done
        [ "$quiet" -eq 0 ] && [ "$waiver_old" -gt 0 ] && info "$waiver_old waiver entries older than $cutoff"
        if [ "$total_rows" -gt "$SPDD_WAIVER_MAX_ROWS" ]; then
            [ "$quiet" -eq 0 ] && info "waiver log has $total_rows entries (> $SPDD_WAIVER_MAX_ROWS)"
        fi
    fi

    local r
    for r in spdd/review/*.md; do
        [ -e "$r" ] || continue
        d="$(file_last_commit_date "$r")"
        [ -n "$d" ] && [[ "$d" < "$cutoff" ]] || continue
        review_count=$((review_count + 1))
        [ "$quiet" -eq 0 ] && info "review $(basename "$r"): last commit $d (< $cutoff), archivable"
    done

    if [ "$quiet" -eq 1 ]; then
        local total
        total=$((waiver_old + review_count))
        [ "$total" -gt 0 ] && info "check: $waiver_old waivers, $review_count reviews archivable"
    fi
    return 0
}

cmd_file() {
    local path="" superseded=""
    while [ $# -gt 0 ]; do
        case "$1" in
            --superseded-by) [ $# -gt 1 ] || { err "--superseded-by needs a path"; return 2; }; superseded="$2"; shift 2 ;;
            --*) err "unknown option $1"; return 2 ;;
            *) path="$1"; shift ;;
        esac
    done
    [ -n "$path" ] || { err "file requires a path"; usage >&2; return 2; }
    [ -e "$path" ] || { err "no such file: $path"; return 1; }

    local type new
    type="$(archive_type_for "$path")"
    [ -n "$type" ] || { err "cannot classify $path (expected spdd/analysis/, spdd/prompt/, or spdd/review/)"; return 1; }
    new="$ARCHIVE_DIR/$type/$(basename "$path")"
    move_file "$path" "$new"

    append_archive_metadata "$new" "$(today)" "" "${superseded:-}"

    rewrite_after_moves
    stage_result
    info "archived $path -> $new"
}

cmd_waivers() {
    local days="$SPDD_ARCHIVE_AFTER_DAYS"
    while [ $# -gt 0 ]; do
        case "$1" in
            --days) [ $# -gt 1 ] || { err "--days needs a value"; return 2; }; days="$2"; shift 2 ;;
            --*) err "unknown option $1"; return 2 ;;
            *) err "unexpected argument $1"; usage >&2; return 2 ;;
        esac
    done
    # Reject a non-non-negative integer: GNU `date -d "--1 days"` silently means one day back.
    case "$days" in
        ''|*[!0-9]*) err "--days must be a non-negative integer (got '$days')"; return 2 ;;
    esac

    [ -d "$WAIVER_DIR" ] || { info "no waiver entries at $WAIVER_DIR"; return 0; }

    local cutoff f date month archive_file heading archived_count=0
    cutoff="$(cutoff_date "$days")"

    for f in "$WAIVER_DIR"/*.md; do
        [ -f "$f" ] || continue
        [ "$(basename "$f")" = "README.md" ] && continue
        date="$(basename "$f" | sed -nE 's/^([0-9]{4}-[0-9]{2}-[0-9]{2})-.*/\1/p')"
        [ -n "$date" ] || continue
        if [[ "$date" < "$cutoff" ]]; then
            month="${date:0:7}"
            archive_file="$ARCHIVE_DIR/lightweight-waiver-${month}.md"
            mkdir -p "$ARCHIVE_DIR"
            if [ ! -f "$archive_file" ]; then
                printf '# Lightweight Waiver Archive: %s\n\nArchived: %s\n\n---\n\n' "$month" "$(today)" > "$archive_file"
            fi
            heading="$(head -1 "$f")"
            if ! grep -qF "$heading" "$archive_file" 2>/dev/null; then
                printf '%s\n\n' "$(cat "$f")" >> "$archive_file"
                archived_count=$((archived_count + 1))
            fi
            rm -f "$f"
        fi
    done

    # -A so the deleted entry files are staged together with the monthly archive.
    git add -A -- "$WAIVER_DIR" "$ARCHIVE_DIR"/lightweight-waiver-*.md 2>/dev/null || true
    info "waivers: archived $archived_count entries older than $cutoff"
}

# --- dispatch ----------------------------------------------------------------

cmd="${1:-}"
case "$cmd" in
    check)   shift; cmd_check "$@" ;;
    file)    shift; cmd_file "$@" ;;
    waivers) shift; cmd_waivers "$@" ;;
    ''|-h|--help|help) usage; exit 0 ;;
    *) err "unknown subcommand '$cmd'"; usage >&2; exit 2 ;;
esac
