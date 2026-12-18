#!/usr/bin/env bash
set -euo pipefail

PAYLOAD="$(cat)"

python3 - "$PAYLOAD" <<'PY'
import json, re, sys

try:
    data = json.loads(sys.argv[1])
except Exception:
    sys.exit(0)

cmd = (data.get("tool_input") or {}).get("command") or ""
if not isinstance(cmd, str) or not cmd.strip():
    sys.exit(0)

CHECKS = [
    (r"(^|[;&|\s])git(\s+\S+)*\s+push(\s+\S+)*\s+(--force|-f|--force-with-lease)(\s|$)", "Blocked force-push command."),
    (r"(^|[;&|\s])git(\s+\S+)*\s+reset(\s+\S+)*\s+--hard(\s|$)", "Blocked git reset --hard to protect uncommitted changes."),
    (r"(^|[;&|\s])git(\s+\S+)*\s+clean(\s+\S+)*\s+-[a-zA-Z]*f", "Blocked git clean -f to protect untracked files."),
    (r"(^|[;&|\s])rm\s+-[a-zA-Z]*r[a-zA-Z]*f[a-zA-Z]*\s+(/|~|\$HOME|\.)(\s|$)", "Blocked destructive recursive rm target."),
    (r"(^|[;&|\s/])(\.env(\.[A-Za-z0-9_.-]+)?|\.ssh/|id_rsa|id_ed25519|\.aws/credentials)(\s|$|['\"])", "Blocked shell access to secrets/credentials."),
]

for pattern, reason in CHECKS:
    if re.search(pattern, cmd):
        print(json.dumps({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason,
            }
        }))
        sys.exit(0)
PY
