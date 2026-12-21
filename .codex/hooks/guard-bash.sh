#!/usr/bin/env bash
set -euo pipefail

python=python3
if ! command -v python3 >/dev/null; then
  root=$(git rev-parse --show-toplevel) || exit 2
  prefix=$(nix --extra-experimental-features "nix-command flakes" build \
    --offline --no-link --no-update-lock-file --print-out-paths "$root#hook-python") || exit 2
  python="$prefix/bin/python3"
fi

"$python" - 3<&0 <<'PY'
import json, re, sys

try:
    with open(3) as payload:
        data = json.load(payload)
except Exception:
    sys.exit(0)

cmd = (data.get("tool_input") or {}).get("command") or ""
if not isinstance(cmd, str) or not cmd.strip():
    sys.exit(0)

CHECKS = [
    (r"(^|[;&|\s])git(\s+\S+)*\s+push(\s+\S+)*\s+(--force|-f|--force-with-lease)(\s|$)", "Blocked force-push command."),
    (r"(^|[;&|\s])git(\s+\S+)*\s+(commit|push)(\s+\S+)*\s+(--no-verify|-n)(\s|$)", "Blocked bypassing verification hooks with --no-verify."),
    (r"(^|[;&|\s])git(\s+\S+)*\s+reset(\s+\S+)*\s+--hard(\s|$)", "Blocked git reset --hard to protect uncommitted changes."),
    (r"(^|[;&|\s])git(\s+\S+)*\s+clean(\s+\S+)*\s+-[a-zA-Z]*f", "Blocked git clean -f to protect untracked files."),
    (r"(^|[;&|\s])rm\s+-[a-zA-Z]*r[a-zA-Z]*f[a-zA-Z]*\s+(/|~|\$HOME|\.)(\s|$)", "Blocked destructive recursive rm target."),
    (r"(^|[;&|\s])(mkfs(\.[a-z0-9]+)?|wipefs|parted|sgdisk|fdisk|cfdisk|disko)(\s|$)", "Blocked host-disk partitioning or formatting command."),
    (r"(^|[;&|\s])dd(\s+\S+)*\s+of=/dev/", "Blocked direct raw write to /dev/ host device."),
    (r"(^|[;&|\s])cryptsetup(\s+\S+)*\s+(luksFormat|erase|luksErase)(\s|$)", "Blocked destructive cryptsetup operation on host disks."),
    (r"(^|[;&|\s])nixos-rebuild(\s+\S+)*\s+(switch|boot|test)(\s|$)", "Blocked live host nixos-rebuild mutation."),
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
