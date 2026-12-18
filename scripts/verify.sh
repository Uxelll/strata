#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
cd "$ROOT"

run_check() {
  local label="$1"
  shift
  echo "==> Running $label ($*)..."
  "$@"
}

# 1. Node / TypeScript / JavaScript
if [ -f "package.json" ]; then
  if [ -f "pnpm-lock.yaml" ] && command -v pnpm >/dev/null 2>&1; then
    PM=(pnpm run)
  elif [ -f "bun.lock" ] || [ -f "bun.lockb" ]; then
    PM=(bun run)
  elif [ -f "yarn.lock" ] && command -v yarn >/dev/null 2>&1; then
    PM=(yarn)
  else
    PM=(npm run)
  fi

  has_script() {
    node -e "const p=require('./package.json'); process.exit(p.scripts && p.scripts['$1'] ? 0 : 1)" 2>/dev/null
  }

  has_script typecheck && run_check "typecheck" "${PM[@]}" typecheck
  has_script lint      && run_check "lint" "${PM[@]}" lint
  has_script test      && run_check "test" "${PM[@]}" test
  exit 0
fi

# 2. Python
if [ -f "pyproject.toml" ] || [ -f "pytest.ini" ]; then
  if command -v uv >/dev/null 2>&1 && [ -f "uv.lock" ]; then
    run_check "pytest" uv run pytest -q
  elif command -v pytest >/dev/null 2>&1; then
    run_check "pytest" pytest -q
  fi
  exit 0
fi

# 3. Rust
if [ -f "Cargo.toml" ] && command -v cargo >/dev/null 2>&1; then
  run_check "cargo test" cargo test --quiet
  exit 0
fi

# 4. Go
if [ -f "go.mod" ] && command -v go >/dev/null 2>&1; then
  run_check "go test" go test ./...
  exit 0
fi

# 5. Makefile fallback
if [ -f "Makefile" ] && grep -qE '^test:' Makefile; then
  run_check "make test" make test
  exit 0
fi

echo "No standard test runner detected; skipping."
