#!/usr/bin/env bash
set -uo pipefail

INPUT="$(cat)"
if printf '%s' "$INPUT" | grep -q '"stop_hook_active"[[:space:]]*:[[:space:]]*true'; then
  exit 0
fi

ROOT="${CLAUDE_PROJECT_DIR:-$(git rev-parse --show-toplevel 2>/dev/null || pwd)}"
cd "$ROOT" || exit 0

if command -v git >/dev/null 2>&1 && git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  [ -z "$(git status --porcelain)" ] && exit 0
fi

VERIFY_SCRIPT="$ROOT/scripts/verify.sh"
[ ! -x "$VERIFY_SCRIPT" ] && exit 0

if ! OUTPUT="$("$VERIFY_SCRIPT" 2>&1)"; then
  {
    echo "Stop hook blocked completion: scripts/verify.sh failed."
    echo "Fix the failure and re-verify before finishing:"
    printf '%s\n' "$OUTPUT" | tail -n 60
  } >&2
  exit 2
fi
exit 0
