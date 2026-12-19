#!/usr/bin/env bash
set -euo pipefail

root=$(git rev-parse --show-toplevel)
cd "$root"
mode=${1:-check}
case "$mode" in
  check-fast|test-core|test-integration|test-ui|check) ;;
  *) echo "Unknown verification target: $mode" >&2; exit 2 ;;
esac
umask 077
mkdir -p artifacts
run=$(mktemp -d "artifacts/$mode.XXXXXXXX")
echo "Verification artifacts: $run"

verify() {
  if ! command -v nix >/dev/null; then
    echo "Verification requires Nix to run Strata's flake checks and Rust tests." >&2
    return 1
  fi
  local nix_cmd=(nix --extra-experimental-features 'nix-command flakes')
  local build=("${nix_cmd[@]}" build --no-link --no-update-lock-file --cores 5 --max-jobs 1 -L)
  local system desktop
  case "$mode" in
    check-fast)
      git diff --check
      git diff --cached --check
      shellcheck tests/*.sh scripts/*.sh .codex/hooks/*.sh .githooks/pre-push
      bash tests/verification.sh
      cargo metadata --format-version 1 --no-deps --locked --offline >/dev/null
      python3 -c 'import ast, pathlib; [ast.parse(p.read_text(), str(p)) for p in pathlib.Path("tests").glob("*.py")]'
      nix-instantiate --parse flake.nix >/dev/null
      ;;
    test-core) "${build[@]}" .#test-core ;;
    test-ui)
      desktop=$("${build[@]}" --print-out-paths .#strata-desktop)
      timeout 240 bash scripts/test-ui.sh "$root/$run" "$desktop"
      ;;
    test-integration|check)
      system=$("${nix_cmd[@]}" eval --impure --raw --expr builtins.currentSystem)
      local checks=(app)
      if [[ $mode == check ]]; then
        checks+=(origin stateless storage performance network security desktop design-system orchestration matrix)
      fi
      echo "Running ${#checks[@]} Strata checks for $system, including Rust tests..."
      # Release each NixOS evaluation before loading the next profile set.
      local target
      for target in "${checks[@]}"; do
        echo "==> $target"
        "${build[@]}" ".#checks.$system.$target"
      done
      ;;
  esac
}

finish() {
  local code=$?
  printf '{"target":"%s","exit_code":%d}\n' "$mode" "$code" > "$run/summary.json"
  printf "nix --extra-experimental-features 'nix-command flakes' develop -c just %s\n" "$mode" > "$run/reproduce.sh"
  ln -s "${run#artifacts/}" "$run/link"
  mv -Tf "$run/link" artifacts/latest
}
trap finish EXIT
verify 2>&1 | tee "$run/verification.log"
