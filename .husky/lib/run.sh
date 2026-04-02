#!/bin/sh

run_step() {
  step_name="$1"
  shift

  echo "[husky] Running: $step_name"
  "$@"
  rc=$?

  if [ $rc -ne 0 ]; then
    echo "[husky] Failed: $step_name"
    return $rc
  fi

  echo "[husky] Passed: $step_name"
  return 0
}

run_step_with_timeout() {
  timeout_seconds="$1"
  step_name="$2"
  shift 2

  if command -v timeout >/dev/null 2>&1; then
    echo "[husky] Running (timeout ${timeout_seconds}s): $step_name"
    timeout "$timeout_seconds" "$@"
  else
    echo "[husky] Running (no timeout command found): $step_name"
    "$@"
  fi

  rc=$?
  if [ $rc -ne 0 ]; then
    if [ $rc -eq 124 ]; then
      echo "[husky] Timed out after ${timeout_seconds}s: $step_name"
    else
      echo "[husky] Failed: $step_name"
    fi
    return $rc
  fi

  echo "[husky] Passed: $step_name"
  return 0
}