#!/usr/bin/env bash
# Exercise real hook entry points without pushing or changing the checkout.
set -euo pipefail

guard=.codex/hooks/guard-bash.sh
allow=$(printf '%s' '{"tool_input":{"command":"git status"}}' | "$guard")
[[ -z $allow ]]
deny=$(printf '%s' '{"tool_input":{"command":"git reset --hard"}}' | "$guard")
jq -e '.hookSpecificOutput.permissionDecision == "deny"' <<<"$deny" >/dev/null

root=$PWD
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
git init -q "$fixture"
mkdir "$fixture/scripts" "$fixture/bin"
cp scripts/verify.sh "$fixture/scripts/"
for tool in bash git grep mkdir mktemp ln mv tee; do
  ln -s "$(command -v "$tool")" "$fixture/bin/$tool"
done
cd "$fixture"
# A missing runner must both fail the direct check and block completion.
expect_failure() {
  local expected=$1 status=0
  shift
  PATH="$fixture/bin" "$@" >output 2>&1 || status=$?
  [[ $status == "$expected" ]]
  grep -q 'Verification requires Nix' output
  jq -e '.exit_code != 0 and .target == "check"' artifacts/latest/summary.json >/dev/null
}
expect_failure 1 scripts/verify.sh
expect_failure 2 "$root/.codex/hooks/stop-verify.sh" <<<'{}'
"$root/.codex/hooks/stop-verify.sh" <<<'{"stop_hook_active":true}'
