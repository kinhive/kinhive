#!/bin/sh
set -eu

msg_file="$1"
source="${2:-}"

# Skip merge/fixup/squash/revert-generated messages.
if [ "$source" = "merge" ] || [ "$source" = "squash" ] || [ "$source" = "commit" ]; then
  exit 0
fi

if grep -qE '^SPDD: (full|lightweight)$' "$msg_file"; then
  exit 0
fi

cat >>"$msg_file" <<'EOF'

SPDD: lightweight
Instructions-Read: backend.instructions, services.instructions, web.instructions
SPDD-Reason: targeted maintenance change; full SPDD flow not required
EOF

exit 0
