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

docfix=$(mktemp -d)
trap 'rm -rf -- "$fixture" "$docfix"' EXIT
git init -q "$docfix"
printf '# ok\n[good](ok.md)\n' > "$docfix/README.md"
printf 'ok\n' > "$docfix/ok.md"
printf 'Read AGENTS.md.\n' > "$docfix/CLAUDE.md"
git -C "$docfix" add README.md ok.md CLAUDE.md
python3 "$root/scripts/check-docs.py" "$docfix"

printf '# bad\n[missing](nope.md)\n' > "$docfix/README.md"
if python3 "$root/scripts/check-docs.py" "$docfix" >/dev/null 2>&1; then
  echo "check-docs.py failed to catch broken link" >&2
  exit 1
fi
printf '# ok\n[good](ok.md)\n' > "$docfix/README.md"

mkdir -p "$docfix/.agents/skills/s"
printf 'a\n' > "$docfix/.agents/skills/s/SKILL.md"
if python3 "$root/scripts/check-docs.py" "$docfix" >output 2>&1; then
  echo "check-docs.py failed to catch a missing skill mirror" >&2
  exit 1
fi
grep -q 'skills have diverged' output
mkdir -p "$docfix/.claude/skills/s"
cp "$docfix/.agents/skills/s/SKILL.md" "$docfix/.claude/skills/s/SKILL.md"
python3 "$root/scripts/check-docs.py" "$docfix"
printf 'b\n' > "$docfix/.claude/skills/s/SKILL.md"
if python3 "$root/scripts/check-docs.py" "$docfix" >/dev/null 2>&1; then
  echo "check-docs.py failed to catch diverged skills" >&2
  exit 1
fi
rm -rf "$docfix/.agents" "$docfix/.claude"

printf '%0.s#' {1..205} > "$docfix/CLAUDE.md"
if python3 "$root/scripts/check-docs.py" "$docfix" >/dev/null 2>&1; then
  echo "check-docs.py failed to catch bloated CLAUDE.md" >&2
  exit 1
fi
printf 'Read AGENTS.md.\n' > "$docfix/CLAUDE.md"

printf 'SECRET=1\n' > "$docfix/.env"
git -C "$docfix" add .env
if python3 "$root/scripts/check-docs.py" "$docfix" >/dev/null 2>&1; then
  echo "check-docs.py failed to catch tracked .env" >&2
  exit 1
fi
git -C "$docfix" rm -q --cached .env
rm -f "$docfix/.env"

printf 'do not mention strata-watch\n' > "$docfix/AGENTS.md"
if python3 "$root/scripts/check-docs.py" "$docfix" >/dev/null 2>&1; then
  echo "check-docs.py failed to catch retired token" >&2
  exit 1
fi
rm -f "$docfix/AGENTS.md"

printf 'fn main() {}\n' > "$docfix/main.rs"
git -C "$docfix" add main.rs
git -C "$docfix" -c user.name=t -c user.email=t@t commit -qm init
printf 'fn main() {}\n// https://github.com/example/repo/issues/1\n' > "$docfix/main.rs"
python3 "$root/scripts/check-docs.py" "$docfix"
printf 'fn main() {}\n// workaround comment\n' > "$docfix/main.rs"
if python3 "$root/scripts/check-docs.py" "$docfix" >/dev/null 2>&1; then
  echo "check-docs.py failed to catch added non-URL comment" >&2
  exit 1
fi

base=$(git -C "$docfix" rev-parse HEAD)
git -C "$docfix" -c user.name=t -c user.email=t@t commit -qam 'add comment'
head=$(git -C "$docfix" rev-parse HEAD)
python3 "$root/scripts/check-docs.py" "$docfix"
if python3 "$root/scripts/check-docs.py" "$docfix" --pr "$base" "$head" >output 2>&1; then
  echo "check-docs.py missed a committed PR comment" >&2
  exit 1
fi
grep -q 'main.rs: added non-URL comment' output
