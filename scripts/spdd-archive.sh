#!/usr/bin/env bash
# scripts/spdd-archive.sh
#
# Archive finished SPDD artifacts so requirements/, spdd/analysis/, spdd/prompt/
# and spdd/review/ stop growing monotonically. Replaces scripts/archive-waiver-entries.sh
# (its behavior now lives in the `waivers` subcommand).
#
# Subcommands:
#   spdd-archive.sh check [--quiet]
#       List what is archivable. Always exits 0. `--quiet` prints one summary
#       line (or nothing). Called as a pre-commit nudge by
#       scripts/hooks/advisory-spdd-lint.sh.
#   spdd-archive.sh story <n> [--force] [extra-path...]
#       Move a Done story and its bundle (Canvas, analysis, review) into
#       spdd/archive/<story-id>/{requirements,analysis,prompt,review}/.
#       Refuses a non-Done story or one with no living spec unless --force.
#   spdd-archive.sh file <path> [--superseded-by <path>]
#       Archive a single analysis/Canvas/review into spdd/archive/<type>/.
#   spdd-archive.sh waivers [--days N]
#       Archive waiver entries older than N days into
#       spdd/archive/lightweight-waiver-YYYY-MM.md. Idempotent.
#
# Environment:
#   SPDD_ARCHIVE_AFTER_DAYS  cutoff in days (default 30)
#   SPDD_WAIVER_MAX_ROWS     waiver-log row threshold for `check` (default 20)
#
# Every move: git mv, add `archived:` (and `story:`/`superseded-by:` where they
# apply), rewrite relative markdown links and bare repo-path mentions in the
# moved files and every tracked .md that pointed at them, then regenerate the
# dashboard and stage the result (review with `git diff --cached`).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

. "$SCRIPT_DIR/spdd-common.sh"

SPDD_ARCHIVE_AFTER_DAYS="${SPDD_ARCHIVE_AFTER_DAYS:-30}"
SPDD_WAIVER_MAX_ROWS="${SPDD_WAIVER_MAX_ROWS:-20}"
WAIVER_FILE="spdd/review/lightweight-waiver.md"
ARCHIVE_DIR="spdd/archive"

declare -A OLD_NEW_MAP=()   # old repo-rel path -> new repo-rel path
MOVED_NEW=()                # new repo-rel paths of moved files, in move order
TOUCHED=()                  # files whose links were rewritten

err() { echo "[spdd-archive] error: $*" >&2; }
info() { echo "[spdd-archive] $*"; }

usage() {
    cat <<'EOF'
Usage: spdd-archive.sh <check|story|file|waivers> [options]

  check [--quiet]                 list archivable artifacts (always exits 0)
  story <n> [--force] [extra...]  archive a Done story bundle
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

# --- story helpers -----------------------------------------------------------

find_story_file() {
    local n="$1"
    local -a matches=()
    local f
    for f in requirements/\[User-story-"${n}"\]*.md; do
        [ -e "$f" ] || continue
        matches+=("$f")
    done
    if [ "${#matches[@]}" -eq 0 ]; then
        err "no story file found for User-story-$n"; return 1
    fi
    if [ "${#matches[@]}" -gt 1 ]; then
        err "multiple story files for User-story-$n: ${matches[*]}"; return 1
    fi
    printf '%s' "${matches[0]}"
}

# Print the story's State value (spdd_status_dump); fails when the story has
# no State: line in its ## Status section. A path that is not a regular file
# (a directory named like a story) fails with sed's read error.
story_state() {
    if [ ! -f "$1" ]; then
        sed -n '/^## Status/,/^## [^S]/p' "$1" | grep -m1 'State:' | sed 's/.*State: //'
        return
    fi
    local _f _h1 _title _status has_state state _rest
    IFS="$SPDD_US" read -r _f _h1 _title _status has_state state _rest <<< "$(spdd_status_dump "$1")"
    [ "$has_state" = 1 ] || return 1
    printf '%s\n' "$state"
}

story_slug() {
    local n="$1" story="$2" base
    base="$(basename "$story")"
    base="${base#\[User-story-"$n"\]}"
    base="${base%.md}"
    printf '%s' "$base"
}

story_spec_link() {
    local f="$1" spec dir
    dir="$(dirname "$f")"
    # Prefer an explicit "Spec:" line — interpreted as repo-relative.
    spec="$(grep -m1 -iE '^[-*]?[[:space:]]*Spec:[[:space:]]+[^[:space:]]' "$f" 2>/dev/null | sed -E 's/^[-*]?[[:space:]]*Spec:[[:space:]]+//' || true)"
    if [ -n "$spec" ]; then
        printf '%s' "$(spdd_relpath '.' "$spec" 2>/dev/null || printf '%s' "$spec")"
        return 0
    fi
    # Fallback: first specs/*.md markdown link, relative to the story's dir.
    spec="$(grep -m1 -oE '\]\([^)]*specs/[^)]+\.md[^)]*\)' "$f" 2>/dev/null | sed -E 's/^\]\(//; s/\)$//' || true)"
    if [ -n "$spec" ]; then
        printf '%s' "$(resolve_rel "$dir" "$spec")"
    fi
    return 0
}

# Return the story number whose slug appears in the file's basename (longest
# slug wins), else empty.
infer_story_number() {
    local f="$1" best_num="" best_len=0
    local s num slug len base
    base="$(basename "$f")"
    for s in requirements/\[User-story-*\]*.md; do
        [ -e "$s" ] || continue
        num="$(printf '%s' "$(basename "$s")" | sed -E 's/\[User-story-([0-9]+)\].*/\1/')"
        slug="$(printf '%s' "$(basename "$s")" | sed -E 's/\[User-story-[0-9]+\]//; s/\.md$//')"
        [ -n "$slug" ] || continue
        len="${#slug}"
        if [ "$len" -gt "$best_len" ] && printf '%s' "$base" | grep -qF "$slug"; then
            best_len="$len"; best_num="$num"
        fi
    done
    printf '%s' "$best_num"
}

archive_type_for() {
    case "$1" in
        requirements/*)     printf 'requirements' ;;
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

regen_dashboard() {
    bash scripts/generate-requirements-dashboard.sh
}

stage_result() {
    local f
    for f in "${MOVED_NEW[@]}"; do git add -- "$f" 2>/dev/null || true; done
    for f in "${TOUCHED[@]}"; do git add -- "$f" 2>/dev/null || true; done
    git add -- requirements/README.md 2>/dev/null || true
    info "staged result; review with: git diff --cached"
}

# --- subcommands -------------------------------------------------------------

cmd_check() {
    local quiet=0
    [ "${1:-}" = "--quiet" ] && { quiet=1; shift; }

    local cutoff
    cutoff="$(cutoff_date "$SPDD_ARCHIVE_AFTER_DAYS")"

    local f state d story_count=0 spec_missing=0 waiver_old=0 review_count=0 close_out=0
    local has_state has_spec _x dump="" stop=""
    local -a stories=()

    for f in requirements/\[User-story-*\]*.md; do
        [ -e "$f" ] || continue
        [ -f "$f" ] || { stop="$f"; break; }
        stories+=("$f")
    done
    # All stories in one awk call; has_spec is 1 when story_spec_link would
    # print a path.
    if [ "${#stories[@]}" -gt 0 ]; then
        dump="$(spdd_status_dump --spec "${stories[@]}")"
    fi

    while IFS="$SPDD_US" read -r f _x _x _x has_state state _x _x _x _x has_spec; do
        [ -n "$f" ] || continue
        # A story without a State: line ends the check with status 1, as
        # story_state's failing grep does under set -e.
        [ "$has_state" = 1 ] || exit 1
        d="$(file_last_commit_date "$f")"
        if [ "$state" = "Implemented" ]; then
            [ -n "$d" ] && [[ "$d" < "$cutoff" ]] || continue
            close_out=$((close_out + 1))
            [ "$quiet" -eq 0 ] && info "story ${f##*/}: Implemented, last touched $d (< $cutoff), needs close-out (evidence -> Done, or Deferred/Blocked with reason)"
            continue
        fi
        [ "$state" = "Done" ] || continue
        [ -n "$d" ] && [[ "$d" < "$cutoff" ]] || continue
        story_count=$((story_count + 1))
        if [ "$has_spec" != 1 ]; then
            spec_missing=$((spec_missing + 1))
            [ "$quiet" -eq 0 ] && info "story ${f##*/}: Done, last touched $d (< $cutoff), NO living spec"
        else
            [ "$quiet" -eq 0 ] && info "story ${f##*/}: Done, last touched $d (< $cutoff), archivable"
        fi
    done <<< "$dump"
    # A story path that is not a regular file ends the check where story_state fails on it.
    [ -z "$stop" ] || story_state "$stop" >/dev/null

    if [ -f "$WAIVER_FILE" ]; then
        local first_entry
        first_entry="$(grep -nE '^## [0-9]{4}-[0-9]{2}-[0-9]{2}' "$WAIVER_FILE" | head -1 | cut -d: -f1)"
        if [ -n "$first_entry" ]; then
            local body total_rows
            body="$(tail -n +"$first_entry" "$WAIVER_FILE")"
            total_rows="$(printf '%s\n' "$body" | grep -cE '^## [0-9]{4}-[0-9]{2}-[0-9]{2}' || true)"
            waiver_old="$(printf '%s\n' "$body" | grep -E '^## [0-9]{4}-[0-9]{2}-[0-9]{2}' | awk -v c="$cutoff" '{ if ($2 < c) n++ } END { print n+0 }')"
            [ "$quiet" -eq 0 ] && [ "$waiver_old" -gt 0 ] && info "$waiver_old waiver entries older than $cutoff"
            if [ "$total_rows" -gt "$SPDD_WAIVER_MAX_ROWS" ]; then
                [ "$quiet" -eq 0 ] && info "waiver log has $total_rows entries (> $SPDD_WAIVER_MAX_ROWS)"
            fi
        fi
    fi

    local r
    for r in spdd/review/*.md; do
        [ -e "$r" ] || continue
        [ "$r" = "$WAIVER_FILE" ] && continue
        d="$(file_last_commit_date "$r")"
        [ -n "$d" ] && [[ "$d" < "$cutoff" ]] || continue
        review_count=$((review_count + 1))
        [ "$quiet" -eq 0 ] && info "review $(basename "$r"): last commit $d (< $cutoff), archivable"
    done

    if [ "$quiet" -eq 1 ]; then
        local total
        total=$((story_count + waiver_old + review_count))
        { [ "$total" -gt 0 ] || [ "$close_out" -gt 0 ]; } && info "check: $story_count stories, $waiver_old waivers, $review_count reviews archivable, $close_out implemented awaiting close-out"
    fi
    return 0
}

cmd_story() {
    local force=0 n="" extra=()
    while [ $# -gt 0 ]; do
        case "$1" in
            --force) force=1; shift ;;
            --*) err "unknown option $1"; usage >&2; return 2 ;;
            *) [ -z "$n" ] && { n="$1"; shift; continue; }; extra+=("$1"); shift ;;
        esac
    done
    [ -n "$n" ] || { err "story requires a story number"; usage >&2; return 2; }

    local story state spec slug
    story="$(find_story_file "$n")" || return 1
    state="$(story_state "$story")"
    spec="$(story_spec_link "$story")"
    if [ "$state" != "Done" ] && [ "$force" -eq 0 ]; then
        err "story $n is not Done (state: ${state:-<none>}); pass --force to override"; return 1
    fi
    if [ -z "$spec" ] && [ "$force" -eq 0 ]; then
        err "story $n has no living spec (add a 'Spec: specs/<file>.md' line or a specs/ markdown link, or pass --force)"; return 1
    fi
    slug="$(story_slug "$n" "$story")"

    local -a bundle=()
    bundle+=("$story")
    local f
    for f in spdd/prompt/*"${slug}"* spdd/analysis/*"${slug}"* spdd/review/*"${slug}"*; do
        [ -e "$f" ] || continue
        case "$f" in
            "$WAIVER_FILE"|spdd/review/.gitkeep|spdd/template/*) continue ;;
        esac
        bundle+=("$f")
    done
    bundle+=("${extra[@]}")

    local story_id dest new type
    story_id="User-story-$n"
    dest="$ARCHIVE_DIR/$story_id"
    for f in "${bundle[@]}"; do
        [ -e "$f" ] || { err "bundle path does not exist: $f"; return 1; }
        type="$(archive_type_for "$f")"
        [ -n "$type" ] || { err "cannot classify $f for archiving (expected requirements/, spdd/analysis/, spdd/prompt/, or spdd/review/)"; return 1; }
        new="$dest/$type/$(basename "$f")"
        move_file "$f" "$new"
    done

    local story_new
    story_new="${OLD_NEW_MAP[$story]}"
    append_archive_metadata "$story_new" "$(today)" "" "${spec:-}"

    rewrite_after_moves
    regen_dashboard
    stage_result
    info "story $n archived under $dest/"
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
    [ -n "$type" ] || { err "cannot classify $path (expected requirements/, spdd/analysis/, spdd/prompt/, or spdd/review/)"; return 1; }
    new="$ARCHIVE_DIR/$type/$(basename "$path")"
    move_file "$path" "$new"

    local story_meta
    story_meta="$(infer_story_number "$path")"
    append_archive_metadata "$new" "$(today)" "${story_meta:-}" "${superseded:-}"

    rewrite_after_moves
    regen_dashboard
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

    [ -f "$WAIVER_FILE" ] || { info "no waiver file at $WAIVER_FILE"; return 0; }

    local cutoff first_entry
    cutoff="$(cutoff_date "$days")"
    first_entry="$(grep -nE '^## [0-9]{4}-[0-9]{2}-[0-9]{2}' "$WAIVER_FILE" | head -1 | cut -d: -f1)"
    [ -n "$first_entry" ] || { info "no waiver entries in $WAIVER_FILE"; return 0; }

    local header body
    header="$(head -n "$((first_entry - 1))" "$WAIVER_FILE")"
    body="$(tail -n +"$first_entry" "$WAIVER_FILE")"

    local keep_entries="" current_entry="" current_date="" archived_count=0
    local month archive_file entry_header line

    flush_entry() {
        if [ -z "$current_entry" ] || [ -z "$current_date" ]; then return; fi
        if [[ "$current_date" < "$cutoff" ]]; then
            month="${current_date:0:7}"
            archive_file="$ARCHIVE_DIR/lightweight-waiver-${month}.md"
            mkdir -p "$ARCHIVE_DIR"
            if [ ! -f "$archive_file" ]; then
                printf '# Lightweight Waiver Archive: %s\n\nArchived: %s\n\n---\n\n' "$month" "$(today)" > "$archive_file"
            fi
            entry_header="$(printf '%s' "$current_entry" | head -1)"
            if ! grep -qF "$entry_header" "$archive_file" 2>/dev/null; then
                printf '%s\n\n' "$current_entry" >> "$archive_file"
                archived_count=$((archived_count + 1))
            fi
        else
            keep_entries="${keep_entries}${current_entry}
"
        fi
        current_entry=""
        current_date=""
    }

    while IFS= read -r line || [ -n "$line" ]; do
        if printf '%s\n' "$line" | grep -qE '^## [0-9]{4}-[0-9]{2}-[0-9]{2}'; then
            flush_entry
            current_entry="$line"
            current_date="$(printf '%s\n' "$line" | sed -nE 's/^## ([0-9]{4}-[0-9]{2}-[0-9]{2}).*/\1/p')"
        else
            [ -n "$current_entry" ] && current_entry="${current_entry}
${line}"
        fi
    done <<< "$body"
    flush_entry

    printf '%s\n\n%s' "$header" "$keep_entries" > "$WAIVER_FILE"
    awk 'NF{last=NR} {buf[NR]=$0} END{for(i=1;i<=last;i++) print buf[i]}' "$WAIVER_FILE" > "$WAIVER_FILE.tmp" && mv "$WAIVER_FILE.tmp" "$WAIVER_FILE"

    git add -- "$WAIVER_FILE" "$ARCHIVE_DIR"/lightweight-waiver-*.md 2>/dev/null || true
    info "waivers: archived $archived_count entries older than $cutoff"
}

# --- dispatch ----------------------------------------------------------------

cmd="${1:-}"
case "$cmd" in
    check)   shift; cmd_check "$@" ;;
    story)   shift; cmd_story "$@" ;;
    file)    shift; cmd_file "$@" ;;
    waivers) shift; cmd_waivers "$@" ;;
    ''|-h|--help|help) usage; exit 0 ;;
    *) err "unknown subcommand '$cmd'"; usage >&2; exit 2 ;;
esac
