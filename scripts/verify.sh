#!/usr/bin/env bash
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

if ! command -v nix >/dev/null 2>&1; then
  echo "Verification requires Nix to run Strata's flake checks and Rust tests." >&2
  exit 1
fi

# Match Justfile's check recipe on the host platform. The app check runs Rust tests.
nix_cmd=(nix --extra-experimental-features 'nix-command flakes')
system="$("${nix_cmd[@]}" eval --impure --raw --expr builtins.currentSystem)"
checks=(origin stateless storage performance network security desktop design-system orchestration matrix app)

echo "Running ${#checks[@]} Strata checks for $system, including Rust tests..."
exec "${nix_cmd[@]}" build --no-link --no-update-lock-file "${checks[@]/#/.#checks.$system.}"
