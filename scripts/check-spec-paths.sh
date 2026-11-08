#!/usr/bin/env bash
# scripts/check-spec-paths.sh [--self-test] [--list] [root]
#
# Path-rot gate for the living specs (Story 329): every repo-relative file
# path named in a code span of specs/*.md must exist in the checked tree.
# A claim is a token under a known root (packages/, scripts/, tests/, specs/,
# docs/, infra/) that ends in a file extension. A glob, a bare directory or an
# angle-bracket placeholder (`specs/<name>.md`) makes no claim about one file,
# so each is reported as advisory. A symbol
# suffix (`file.rs::test_name`) is stripped before the file check, because
# symbol membership is out of scope. Paths legitimately absent from the tree
# (generated at build, supplied by a deployment) are listed in
# specs/path-allowlist.txt as `<path> # <reason>`; the conformance audit
# reviews that list and prunes entries whose reason is gone.
#
# Usage: ./scripts/check-spec-paths.sh [--self-test] [--list] [root]
#   --self-test  prove both directions on a fixture: an existing path passes,
#                a removed path fails naming spec:line and path, a glob and a
#                directory do not fail, an allowlisted path passes and fails
#                again once its entry is removed, and an entry with no reason
#                fails
#   --list       print every distinct verified path
#   root         tree to check (default: the repository root)
#
# Exit 0 when every file path exists or is allowlisted, 1 on a missing path
# or a malformed allowlist entry, 2 on a usage error.

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

SELF_TEST=0
SHOW_LIST=0
ROOT="$REPO_ROOT"
for arg in "$@"; do
    case "$arg" in
        --self-test) SELF_TEST=1 ;;
        --list) SHOW_LIST=1 ;;
        -*) printf 'unknown flag: %s\n' "$arg" >&2; exit 2 ;;
        *) ROOT="$arg" ;;
    esac
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
OCCURRENCES="$WORK/occurrences"

declare -A GLOBS=()
declare -A DIRECTORIES=()
declare -A PLACEHOLDERS=()

trim() {
    local s="$1"
    s="${s#"${s%%[![:space:]]*}"}"
    s="${s%"${s##*[![:space:]]}"}"
    printf '%s' "$s"
}

# One "<line>\t<token>" entry per code-span token. Fenced blocks are skipped:
# they carry examples (SQL, mermaid), not claims about the current tree.
extract_tokens() {
    awk '
        BEGIN { q = sprintf("%c", 39); edges = "][)(}{<>," q ".;:" }
        function trim_edges(s, c) {
            while (length(s) > 0) {
                c = substr(s, 1, 1)
                if (index(edges, c) > 0) s = substr(s, 2); else break
            }
            while (length(s) > 0) {
                c = substr(s, length(s), 1)
                if (index(edges, c) > 0) s = substr(s, 1, length(s) - 1); else break
            }
            return s
        }
        /^[[:space:]]*```/ { fence = !fence; next }
        fence { next }
        {
            rest = $0
            while (match(rest, /`[^`]*`/)) {
                span = substr(rest, RSTART + 1, RLENGTH - 2)
                rest = substr(rest, RSTART + RLENGTH)
                n = split(span, parts, /[[:space:]]+/)
                for (i = 1; i <= n; i++) {
                    tok = trim_edges(parts[i])
                    if (tok != "") printf "%d\t%s\n", FNR, tok
                }
            }
        }' "$@"
}

# record <spec file> <line> <token>: keep the token when it is a file claim,
# otherwise classify the glob or directory as advisory.
record() {
    local spec="$1" line="$2" tok="$3" path="$3"
    path="${path%%::*}"
    if [[ "$path" =~ ^(.*):[0-9]+$ ]]; then
        path="${BASH_REMATCH[1]}"
    fi
    case "$path" in
        packages/* | scripts/* | tests/* | specs/* | docs/* | infra/*) ;;
        *) return 0 ;;
    esac
    if [[ "$path" == *'*'* || "$path" == *'?'* ]]; then
        GLOBS["$path"]=1
        return 0
    fi
    if [[ "$path" == *'<'* || "$path" == *'>'* ]]; then
        PLACEHOLDERS["$path"]=1
        return 0
    fi
    if [[ "$path" == */ ]]; then
        DIRECTORIES["$path"]=1
        return 0
    fi
    [[ "$path" =~ \.[A-Za-z0-9]+$ ]] || return 0
    printf '%s:%s\t%s\n' "$spec" "$line" "$path" >>"$OCCURRENCES"
}

# check_tree <root> [--list]: the audit itself. Sets FINDINGS (missing paths
# plus malformed allowlist entries) for the caller.
check_tree() {
    local root="$1" show_list="${2:-}"
    local allowfile="$root/specs/path-allowlist.txt"
    local specs_scanned=0 claims=0 verified=0 allowed_absent=0
    local -a missing_paths=() allowed_paths=() noreason=()
    local -a paths=()
    local f rel line tok p raw entry reason

    : >"$OCCURRENCES"
    for f in "$root"/specs/*.md; do
        [ -e "$f" ] || continue
        specs_scanned=$((specs_scanned + 1))
        rel="${f#"$root"/}"
        while IFS=$'\t' read -r line tok; do
            [ -n "$tok" ] || continue
            record "$rel" "$line" "$tok"
        done < <(extract_tokens "$f")
    done
    claims=$(grep -c . "$OCCURRENCES" 2>/dev/null || true)
    claims="${claims:-0}"
    if [ -s "$OCCURRENCES" ]; then
        mapfile -t paths < <(cut -f2 "$OCCURRENCES" | sort -u)
    fi

    local -A allowed=()
    if [ -f "$allowfile" ]; then
        while IFS= read -r raw || [ -n "$raw" ]; do
            entry="$(trim "${raw%%#*}")"
            reason=""
            case "$raw" in
                *'#'*) reason="$(trim "${raw#*#}")" ;;
            esac
            [ -n "$entry" ] || continue
            allowed["$entry"]=1
            allowed_paths+=("$entry")
            [ -n "$reason" ] || noreason+=("$entry")
        done <"$allowfile"
    fi

    for p in "${paths[@]}"; do
        if [ -e "$root/$p" ]; then
            verified=$((verified + 1))
        elif [ -n "${allowed[$p]:-}" ]; then
            allowed_absent=$((allowed_absent + 1))
        else
            missing_paths+=("$p")
        fi
    done

    echo "=== Spec Path Rot (Story 329) ==="
    echo ""
    echo "Spec path claims (code spans in specs/*.md):"
    echo "  ✓ $verified distinct file paths exist ($claims claims across $specs_scanned spec files)"
    if [ "$allowed_absent" -gt 0 ]; then
        echo "  ✓ $allowed_absent allowlisted path(s) absent by design"
    fi
    if [ "${#GLOBS[@]}" -gt 0 ] || [ "${#DIRECTORIES[@]}" -gt 0 ] || [ "${#PLACEHOLDERS[@]}" -gt 0 ]; then
        echo "  ⚠ ${#GLOBS[@]} glob(s), ${#DIRECTORIES[@]} bare director(ies) and ${#PLACEHOLDERS[@]} placeholder(s) skipped: no claim about one file"
    fi
    if [ "$show_list" = "--list" ]; then
        for p in "${paths[@]}"; do
            [ -e "$root/$p" ] && echo "    $p"
        done
    fi

    FINDINGS=0
    for p in "${missing_paths[@]}"; do
        while IFS=$'\t' read -r line tok; do
            [ "$tok" = "$p" ] || continue
            echo "  ✗ $line: $p does not exist"
        done < <(sort -u "$OCCURRENCES")
        FINDINGS=$((FINDINGS + 1))
    done

    for entry in "${noreason[@]}"; do
        echo "  ✗ specs/path-allowlist.txt: entry '$entry' has no # reason"
        FINDINGS=$((FINDINGS + 1))
    done

    local -A claimed=()
    for p in "${paths[@]}"; do claimed["$p"]=1; done
    for entry in "${allowed_paths[@]}"; do
        if [ -n "${claimed[$entry]:-}" ] && [ -e "$root/$entry" ]; then
            echo "  ⚠ specs/path-allowlist.txt: '$entry' exists again; drop the entry"
        elif [ -z "${claimed[$entry]:-}" ]; then
            echo "  ⚠ specs/path-allowlist.txt: '$entry' is claimed by no spec; drop the entry"
        fi
    done

    echo ""
    if [ "$FINDINGS" -eq 0 ]; then
        echo "✓ Every spec path exists."
        return 0
    fi
    echo "✗ Spec path rot: $FINDINGS finding(s). Fix the spec, or list a legitimately absent path in specs/path-allowlist.txt with a # reason."
    return 1
}

run_self_test() {
    local tmp="$WORK/fixture"
    local ok=1
    mkdir -p "$tmp/packages/backend/src" "$tmp/packages/deploy" "$tmp/specs"
    : >"$tmp/packages/backend/src/lib.rs"

    cat >"$tmp/specs/demo.md" <<'FIXTURE'
# Spec: Demo

Existing: `packages/backend/src/lib.rs`.
Allowlisted: `packages/deploy/generated.toml`.
Glob: `packages/**/*.rs`.
Directories: `packages/backend/src` and `packages/backend/src/`.
Symbol: `packages/backend/src/lib.rs::some_test`.
Placeholder: `specs/<name>.md`.
FIXTURE
    printf '%s\n' '# fixture allowlist' 'packages/deploy/generated.toml # generated by the fixture build' \
        >"$tmp/specs/path-allowlist.txt"

    local out rc
    out="$(bash "${BASH_SOURCE[0]}" "$tmp" 2>&1)"
    rc=$?
    [ "$rc" -eq 0 ] && echo "  ✓ pass case: existing path, allowlisted absent path, glob, directory, placeholder and symbol suffix (exit 0)" \
        || { echo "  ✗ pass case: expected exit 0, got $rc"; echo "$out" | sed 's/^/      /'; ok=0; }
    case "$out" in
        *"1 placeholder(s) skipped"*)
            echo "  ✓ a <…> placeholder is advisory, never a path claim" ;;
        *)
            echo "  ✗ placeholder not reported as advisory"; echo "$out" | sed 's/^/      /'; ok=0 ;;
    esac

    cat >>"$tmp/specs/demo.md" <<'FIXTURE'
Missing: `packages/backend/src/gone.rs`.
FIXTURE
    printf '%s\n' 'packages/backend/src/gone.rs # generated by the fixture build' >>"$tmp/specs/path-allowlist.txt"
    out="$(bash "${BASH_SOURCE[0]}" "$tmp" 2>&1)"
    rc=$?
    [ "$rc" -eq 0 ] && echo "  ✓ allowlisted missing path does not fail (exit 0)" \
        || { echo "  ✗ allowlisted missing path: expected exit 0, got $rc"; echo "$out" | sed 's/^/      /'; ok=0; }

    sed -i '/gone\.rs/d' "$tmp/specs/path-allowlist.txt"
    out="$(bash "${BASH_SOURCE[0]}" "$tmp" 2>&1)"
    rc=$?
    [ "$rc" -ne 0 ] && echo "  ✓ removing the allowlist entry fails the check (exit $rc)" \
        || { echo "  ✗ removing the allowlist entry: expected non-zero exit, got 0"; ok=0; }
    case "$out" in
        *"specs/demo.md:9: packages/backend/src/gone.rs does not exist"*)
            echo "  ✓ failure names the spec file, line and path" ;;
        *)
            echo "  ✗ failure does not name specs/demo.md:9 and the missing path"; echo "$out" | sed 's/^/      /'; ok=0 ;;
    esac

    printf '%s\n' 'packages/backend/src/gone.rs' >>"$tmp/specs/path-allowlist.txt"
    out="$(bash "${BASH_SOURCE[0]}" "$tmp" 2>&1)"
    rc=$?
    [ "$rc" -ne 0 ] && case "$out" in
        *"entry 'packages/backend/src/gone.rs' has no # reason"*)
            echo "  ✓ an allowlist entry without a reason fails (exit $rc)" ;;
        *) echo "  ✗ reasonless allowlist entry not reported"; echo "$out" | sed 's/^/      /'; ok=0 ;;
    esac \
        || { echo "  ✗ reasonless allowlist entry: expected non-zero exit, got 0"; ok=0; }

    printf '%s\n' 'packages/backend/src/gone.rs # generated by the fixture build' >"$tmp/specs/path-allowlist.txt"
    echo '# fixture allowlist' >>"$tmp/specs/path-allowlist.txt"
    out="$(bash "${BASH_SOURCE[0]}" "$tmp" 2>&1)"
    rc=$?
    [ "$rc" -eq 0 ] && case "$out" in
        *"is claimed by no spec"*)
            echo "  ⚠ stale allowlist entry is reported advisory" ;;
        *) : ;;
    esac || true

    if [ "$ok" -eq 1 ]; then
        echo "✓ self-test passed: an absent path fails with spec:line and path, allowlisting clears it, globs, directories and placeholders never fail"
        return 0
    fi
    echo "✗ self-test failed"
    return 1
}

if [ "$SELF_TEST" = 1 ]; then
    echo "=== Spec Path Rot Self-Test (fixture: $WORK) ==="
    run_self_test
    exit $?
fi

check_tree "$ROOT" "$([ "$SHOW_LIST" = 1 ] && echo --list)"
exit $?
