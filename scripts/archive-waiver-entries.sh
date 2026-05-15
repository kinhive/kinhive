#!/usr/bin/env bash
# scripts/archive-waiver-entries.sh
#
# Archive lightweight waiver entries older than 30 days to monthly archive files.
# Run manually: bash scripts/archive-waiver-entries.sh
# Idempotent: re-running won't duplicate already-archived entries.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

WAIVER_FILE="spdd/review/lightweight-waiver.md"
ARCHIVE_DIR="spdd/archive"
CUTOFF_DAYS="${ARCHIVE_WAIVER_DAYS:-30}"

if [ ! -f "$WAIVER_FILE" ]; then
  echo "[archive-waiver] No waiver file found at $WAIVER_FILE"
  exit 0
fi

# Calculate cutoff date (entries older than this get archived)
cutoff_date="$(date -u -d "-${CUTOFF_DAYS} days" '+%Y-%m-%d' 2>/dev/null || date -u -v-${CUTOFF_DAYS}d '+%Y-%m-%d')"
echo "[archive-waiver] Archiving entries older than $cutoff_date"

# Split the file into header (everything before first ## entry) and entries.
# Header is from line 1 to the "---" separator (inclusive).
header_end=$(grep -n '^---$' "$WAIVER_FILE" | head -1 | cut -d: -f1)
if [ -z "$header_end" ]; then
  echo "[archive-waiver] Could not find header separator (---) in $WAIVER_FILE"
  exit 1
fi

header="$(head -n "$header_end" "$WAIVER_FILE")"
body="$(tail -n +"$((header_end + 1))" "$WAIVER_FILE")"

# Parse entries: each starts with "## YYYY-MM-DD"
# We'll process them and split into keep vs archive.
keep_entries=""
archived_count=0

current_entry=""
current_date=""

while IFS= read -r line || [ -n "$line" ]; do
  if echo "$line" | grep -qE '^## [0-9]{4}-[0-9]{2}-[0-9]{2}'; then
    # New entry starting — flush previous if exists
    if [ -n "$current_entry" ] && [ -n "$current_date" ]; then
      if [[ "$current_date" < "$cutoff_date" ]]; then
        # Archive this entry
        month="${current_date:0:7}"  # YYYY-MM
        archive_file="$ARCHIVE_DIR/lightweight-waiver-${month}.md"
        mkdir -p "$ARCHIVE_DIR"
        if [ ! -f "$archive_file" ]; then
          echo "# Lightweight Waiver Archive: $month" > "$archive_file"
          echo "" >> "$archive_file"
          echo "Archived: $(date -u '+%Y-%m-%d')" >> "$archive_file"
          echo "" >> "$archive_file"
          echo "---" >> "$archive_file"
          echo "" >> "$archive_file"
        fi
        # Check if entry already exists in archive (idempotency)
        entry_header="$(echo "$current_entry" | head -1)"
        if ! grep -qF "$entry_header" "$archive_file" 2>/dev/null; then
          echo "$current_entry" >> "$archive_file"
          echo "" >> "$archive_file"
          archived_count=$((archived_count + 1))
        fi
      else
        # Keep this entry
        keep_entries="${keep_entries}${current_entry}
"
      fi
    fi
    current_entry="$line"
    current_date="$(echo "$line" | sed -nE 's/^## ([0-9]{4}-[0-9]{2}-[0-9]{2}).*/\1/p')"
  else
    if [ -n "$current_entry" ]; then
      current_entry="${current_entry}
${line}"
    fi
  fi
done <<< "$body"

# Flush last entry
if [ -n "$current_entry" ] && [ -n "$current_date" ]; then
  if [[ "$current_date" < "$cutoff_date" ]]; then
    month="${current_date:0:7}"
    archive_file="$ARCHIVE_DIR/lightweight-waiver-${month}.md"
    mkdir -p "$ARCHIVE_DIR"
    if [ ! -f "$archive_file" ]; then
      echo "# Lightweight Waiver Archive: $month" > "$archive_file"
      echo "" >> "$archive_file"
      echo "Archived: $(date -u '+%Y-%m-%d')" >> "$archive_file"
      echo "" >> "$archive_file"
      echo "---" >> "$archive_file"
      echo "" >> "$archive_file"
    fi
    entry_header="$(echo "$current_entry" | head -1)"
    if ! grep -qF "$entry_header" "$archive_file" 2>/dev/null; then
      echo "$current_entry" >> "$archive_file"
      echo "" >> "$archive_file"
      archived_count=$((archived_count + 1))
    fi
  else
    keep_entries="${keep_entries}${current_entry}
"
  fi
fi

# Rewrite the active waiver file with only recent entries
{
  echo "$header"
  echo ""
  echo "$keep_entries"
} > "$WAIVER_FILE"

# Remove trailing blank lines
sed -i -e :a -e '/^\n*$/{$d;N;ba' -e '}' "$WAIVER_FILE"

echo "[archive-waiver] Archived $archived_count entries. Active file retains recent entries."
if [ "$archived_count" -gt 0 ]; then
  echo "[archive-waiver] Archive files created in $ARCHIVE_DIR/"
  ls "$ARCHIVE_DIR"/lightweight-waiver-*.md 2>/dev/null | while read -r f; do
    echo "  $f"
  done
fi
