#!/usr/bin/env bash
set -uo pipefail

if grep -q '"stop_hook_active"[[:space:]]*:[[:space:]]*true'; then
  exit 0
fi

cd "$(git rev-parse --show-toplevel)" || exit 2
status=$(git status --porcelain) || exit 2
[[ -n "$status" ]] || exit 0

# Exit 2 reports a blocking error to Codex even outside the development shell.
if ! scripts/verify.sh; then
  echo "Strata checks failed. Inspect the verification output before finishing." >&2
  exit 2
fi
