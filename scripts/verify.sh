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
  local cores=${STRATA_VERIFY_CORES:-$(nproc 2>/dev/null || echo 4)}
  local jobs=${STRATA_VERIFY_JOBS:-2}
  local build=("${nix_cmd[@]}" build --no-link --no-update-lock-file --cores "$cores" --max-jobs "$jobs" -L)
  local system desktop
  case "$mode" in
    check-fast)
      git diff --check
      git diff --cached --check
      shellcheck install.sh tests/*.sh scripts/*.sh .codex/hooks/*.sh .claude/hooks/*.sh .githooks/pre-commit .githooks/pre-push
      bash tests/verification.sh
      cargo metadata --format-version 1 --no-deps --locked --offline >/dev/null
      local vendor
      vendor=$("${build[@]}" --print-out-paths .#strata-priv-helper.cargoDeps)
      cargo clippy --config 'source.crates-io.replace-with="vendored-sources"' \
        --config "source.vendored-sources.directory=\"$vendor\"" \
        -p strata-core -p strata-priv-helper --all-targets --locked --offline -- -D warnings
      python3 -c 'import ast, pathlib; [ast.parse(p.read_text(), str(p)) for root in ("tests", "scripts", "nix") for p in pathlib.Path(root).glob("*.py")]'
      ruff check --select E,F,W,B --ignore E501 scripts tests nix
      deadnix --fail flake.nix modules checks nix tests
      local doc_args=()
      if [[ -n ${STRATA_PR_BASE:-} || -n ${STRATA_PR_HEAD:-} ]]; then
        doc_args=(--pr "${STRATA_PR_BASE:?}" "${STRATA_PR_HEAD:?}")
      fi
      python3 scripts/check-docs.py "${doc_args[@]}"
      find flake.nix modules checks nix tests -name '*.nix' -exec nix-instantiate --parse {} + >/dev/null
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
        checks+=(origin stateless storage performance network security desktop design-system orchestration matrix tack-pins)
      fi
      echo "Running ${#checks[@]} Strata checks for $system (cores=$cores, max-jobs=$jobs)..."
      local target targets=()
      for target in "${checks[@]}"; do
        targets+=(".#checks.$system.$target")
      done
      if [[ ${STRATA_VERIFY_SERIAL:-0} == 1 ]]; then
        # Release each NixOS evaluation before loading the next profile set.
        for target in "${targets[@]}"; do
          echo "==> $target"
          "${build[@]}" "$target"
        done
      elif [[ $mode == check && $jobs -ge 2 ]]; then
        # Split the heaviest NixOS evaluations across parallel Nix processes
        # so multi-core hosts aren't bottlenecked on one single-threaded evaluator.
        local pids=() fail=0
        local g1=(".#checks.$system.matrix")
        local g2=(".#checks.$system.performance" ".#checks.$system.app" ".#checks.$system.orchestration" ".#checks.$system.stateless")
        local g3=(".#checks.$system.desktop" ".#checks.$system.origin" ".#checks.$system.storage" ".#checks.$system.network" ".#checks.$system.security" ".#checks.$system.design-system" ".#checks.$system.tack-pins")
        local per_group_cores=$(( (cores + 2) / 3 ))
        (( per_group_cores < 1 )) && per_group_cores=1
        local gbuild=("${nix_cmd[@]}" build --no-link --no-update-lock-file --cores "$per_group_cores" --max-jobs 1 -L)
        "${gbuild[@]}" "${g1[@]}" & pids+=($!)
        "${gbuild[@]}" "${g2[@]}" & pids+=($!)
        "${gbuild[@]}" "${g3[@]}" & pids+=($!)
        for pid in "${pids[@]}"; do
          wait "$pid" || fail=1
        done
        return "$fail"
      else
        "${build[@]}" "${targets[@]}"
      fi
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
