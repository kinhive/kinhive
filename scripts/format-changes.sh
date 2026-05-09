#!/bin/bash
# Post-session code formatter hook
# Run this after editing files during development to ensure all code matches project standards
# Usage: ./scripts/format-changes.sh [--check-only] [--backend] [--frontend] [--all] [--changed-only] [--staged-only] [--no-clippy]

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CHECK_ONLY=0
FORMAT_BACKEND=1
FORMAT_FRONTEND=1
FORMAT_MARKDOWN=1
CHANGED_ONLY=0
RUN_CLIPPY=1
CHANGE_SCOPE="working-tree"

has_changes_matching() {
  local pattern="$1"
  if [ "$CHANGE_SCOPE" = "staged" ]; then
    git diff --name-only --cached | grep -E "$pattern" >/dev/null 2>&1
  else
    git status --porcelain | awk '{print $2}' | grep -E "$pattern" >/dev/null 2>&1
  fi
}

# Parse arguments
while [[ $# -gt 0 ]]; do
  case $1 in
    --check-only)
      CHECK_ONLY=1
      shift
      ;;
    --backend)
      FORMAT_FRONTEND=0
      shift
      ;;
    --frontend)
      FORMAT_BACKEND=0
      shift
      ;;
    --all)
      FORMAT_BACKEND=1
      FORMAT_FRONTEND=1
      shift
      ;;
    --changed-only)
      CHANGED_ONLY=1
      shift
      ;;
    --staged-only)
      CHANGED_ONLY=1
      CHANGE_SCOPE="staged"
      shift
      ;;
    --no-clippy)
      RUN_CLIPPY=0
      shift
      ;;
    *)
      echo "Unknown option: $1"
      exit 1
      ;;
  esac
done

cd "$SCRIPT_DIR"

FAILED=0

if [ $CHANGED_ONLY -eq 1 ]; then
  if [ $FORMAT_FRONTEND -eq 1 ]; then
    if has_changes_matching '^(packages/web/.*\.(ts|tsx|mts|css)|.*\.(ts|tsx|mts|css))$'; then
      FORMAT_FRONTEND=1
    else
      FORMAT_FRONTEND=0
    fi
  fi

  if [ $FORMAT_BACKEND -eq 1 ]; then
    if has_changes_matching '^packages/backend/.*\.rs$'; then
      FORMAT_BACKEND=1
    else
      FORMAT_BACKEND=0
    fi
  fi

  if [ $FORMAT_MARKDOWN -eq 1 ]; then
    if has_changes_matching '\.md$'; then
      FORMAT_MARKDOWN=1
    else
      FORMAT_MARKDOWN=0
    fi
  fi

  if [ $FORMAT_FRONTEND -eq 0 ] && [ $FORMAT_BACKEND -eq 0 ] && [ $FORMAT_MARKDOWN -eq 0 ]; then
    echo "No relevant changed files detected in ${CHANGE_SCOPE}; skipping formatter/linter checks."
    exit 0
  fi
fi

echo "======================================================"
echo "Running post-session code formatting checks..."
echo "======================================================"

# Frontend formatting with Prettier + ESLint
if [ $FORMAT_FRONTEND -eq 1 ]; then
  echo ""
  echo "Frontend (Prettier): Checking formatting..."
  
  if [ $CHECK_ONLY -eq 1 ]; then
    echo "   Mode: CHECK ONLY (no changes)"
    if ! pnpm exec prettier --check 'packages/web/src/'; then
      echo "   [FAIL] Prettier found formatting issues. Run locally: pnpm format"
      FAILED=1
    else
      echo "   [OK] All files are properly formatted"
    fi
  else
    echo "   Mode: AUTO-FIX"
    if pnpm exec prettier --write 'packages/web/src/'; then
      echo "   [OK] Frontend formatting complete"
    else
      echo "   [WARN] Some issues fixed, please review"
    fi
  fi

  echo ""
  echo "Frontend (ESLint): Checking lint rules..."

  if [ $CHECK_ONLY -eq 1 ]; then
    echo "   Mode: CHECK ONLY (no changes)"
    if ! pnpm exec eslint packages/web/src/; then
      echo "   [FAIL] ESLint found issues. Run locally: pnpm lint:fix"
      FAILED=1
    else
      echo "   [OK] All files pass lint"
    fi
  else
    echo "   Mode: AUTO-FIX"
    if pnpm exec eslint --fix packages/web/src/; then
      echo "   [OK] ESLint fixes applied"
    else
      echo "   [WARN] Some issues fixed, please review"
    fi
  fi
fi

# Backend formatting with cargo fmt
if [ $FORMAT_BACKEND -eq 1 ]; then
  echo ""
  echo "Backend (Rust): Formatting Rust files..."
  
  if [ $CHECK_ONLY -eq 1 ]; then
    echo "   Mode: CHECK ONLY (no changes)"
    cd packages/backend
    if cargo fmt --manifest-path Cargo.toml --all -- --check; then
      echo "   [OK] All Rust files are properly formatted"
    else
      echo "   [FAIL] Rust files need formatting. Run locally: cargo fmt --manifest-path packages/backend/Cargo.toml --all"
      FAILED=1
    fi
    cd "$SCRIPT_DIR"
  else
    echo "   Mode: AUTO-FIX"
    cd packages/backend
    if cargo fmt --manifest-path Cargo.toml --all; then
      echo "   [OK] Rust formatting complete"
    else
      echo "   [FAIL] Rust formatting failed"
      FAILED=1
    fi
    cd "$SCRIPT_DIR"
  fi
fi

# Backend linting with cargo clippy
if [ $FORMAT_BACKEND -eq 1 ] && [ $RUN_CLIPPY -eq 1 ]; then
  echo ""
  echo "Backend (Clippy): Checking Rust lints..."
  
  cd packages/backend
  if cargo clippy --manifest-path Cargo.toml -- -D warnings; then
    echo "   [OK] No clippy warnings found"
  else
    echo "   [FAIL] Clippy found warnings. Run locally: cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings"
    FAILED=1
  fi
  cd "$SCRIPT_DIR"
fi

# Markdown formatting with Prettier
if [ $FORMAT_MARKDOWN -eq 1 ]; then
  echo ""
  echo "Markdown (Prettier): Checking formatting..."

  # Collect markdown files — when --changed-only, format only changed .md files
  if [ $CHANGED_ONLY -eq 1 ]; then
    if [ "$CHANGE_SCOPE" = "staged" ]; then
      MD_FILES=$(git diff --name-only --cached | grep '\.md$' || true)
    else
      MD_FILES=$(git status --porcelain | awk '{print $2}' | grep '\.md$' || true)
    fi
  else
    MD_FILES="."
  fi

  if [ -n "$MD_FILES" ]; then
    if [ $CHECK_ONLY -eq 1 ]; then
      echo "   Mode: CHECK ONLY (no changes)"
      if echo "$MD_FILES" | xargs pnpm exec prettier --check 2>/dev/null; then
        echo "   [OK] All markdown files are properly formatted"
      else
        echo "   [FAIL] Markdown formatting issues found. Run locally: pnpm format"
        FAILED=1
      fi
    else
      echo "   Mode: AUTO-FIX"
      if echo "$MD_FILES" | xargs pnpm exec prettier --write 2>/dev/null; then
        echo "   [OK] Markdown formatting complete"
      else
        echo "   [WARN] Some issues fixed, please review"
      fi
    fi
  fi
fi

echo ""
echo "======================================================"

if [ $FAILED -eq 0 ]; then
  echo "[OK] All formatting checks passed!"
  exit 0
else
  echo "[FAIL] Some formatting issues found. See above for details."
  exit 1
fi
