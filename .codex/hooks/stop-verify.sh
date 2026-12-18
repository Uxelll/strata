#!/usr/bin/env bash
set -uo pipefail

PAYLOAD="$(cat)"
if printf '%s' "$PAYLOAD" | grep -q '"stop_hook_active"[[:space:]]*:[[:space:]]*true'; then
  exit 0
fi

ROOT="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
cd "$ROOT" || exit 0

if command -v git >/dev/null 2>&1 && git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  [ -z "$(git status --porcelain)" ] && exit 0
fi

VERIFY_SCRIPT="$ROOT/scripts/verify.sh"
[ ! -x "$VERIFY_SCRIPT" ] && exit 0

if ! OUTPUT="$("$VERIFY_SCRIPT" 2>&1)"; then
  TAIL_OUT="$(printf '%s\n' "$OUTPUT" | tail -n 60)"
  python3 - "$TAIL_OUT" <<'PY'
import json, sys
print(json.dumps({
    "decision": "block",
    "reason": "Verification failed in scripts/verify.sh. Fix the failure and re-verify before finishing:\n\n" + sys.argv[1]
}))
PY
fi
exit 0
