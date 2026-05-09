#!/usr/bin/env bash
set -euo pipefail

export PLAYWRIGHT_BROWSERS_PATH="${PLAYWRIGHT_BROWSERS_PATH:-/ms-playwright}"

mode_args=(--headless)
browser_args=(--browser chrome)

if [ -z "${PLAYWRIGHT_CHROMIUM_EXECUTABLE:-}" ]; then
	while IFS= read -r candidate; do
		PLAYWRIGHT_CHROMIUM_EXECUTABLE="$candidate"
	done < <(find "$PLAYWRIGHT_BROWSERS_PATH" -path '*/chrome-linux*/chrome' -type f 2>/dev/null | sort -r | head -n 1)
fi

if [ -n "${PLAYWRIGHT_CHROMIUM_EXECUTABLE:-}" ]; then
	browser_args+=(--executable-path "$PLAYWRIGHT_CHROMIUM_EXECUTABLE")
fi

if [ "${PLAYWRIGHT_MCP_HEADED:-}" = "1" ]; then
	mode_args=()
	display_id="${DISPLAY##*:}"
	display_id="${display_id%%.*}"

	if [ -z "$display_id" ] || [ ! -S "/tmp/.X11-unix/X${display_id}" ]; then
		mode_args=(--headless)
	fi
fi

exec pnpm exec playwright-mcp "${browser_args[@]}" --no-sandbox --isolated "${mode_args[@]}"
