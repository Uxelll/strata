#!/usr/bin/env bash
# Exercise Nix's real derivation identities without compiling any Rust.
set -euo pipefail
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
git ls-files -z | tar --null -T - -cf - | tar -C "$fixture" -xf -

paths() {
  nix eval --raw --no-update-lock-file "path:$fixture#packages.x86_64-linux" \
    --apply 'p: builtins.concatStringsSep " " [
      p.strata-desktop.dependencies.outPath p.strata-priv-helper.outPath p.strata-desktop.outPath
    ]'
}

baseline=$(paths)
read -r deps helper app <<< "$baseline"
echo '// desktop-only edit' >> "$fixture/crates/strata-desktop/src/main.rs"
edited=$(paths)
read -r next_deps next_helper next_app <<< "$edited"
[[ $deps == "$next_deps" && $helper == "$next_helper" && $app != "$next_app" ]] ||
  { echo "Desktop edit must invalidate only the desktop package" >&2; exit 1; }

echo '// shared edit' >> "$fixture/crates/strata-core/src/lib.rs"
edited=$(paths)
read -r next_deps core_helper core_app <<< "$edited"
[[ $deps == "$next_deps" && $helper != "$core_helper" && $next_app != "$core_app" ]] ||
  { echo "Shared code must invalidate both packages, keeping dependencies" >&2; exit 1; }

echo '# dependency input' >> "$fixture/crates/strata-desktop/Cargo.toml"
edited=$(paths)
[[ ${edited%% *} != "$deps" ]] ||
  { echo "Cargo manifest change did not invalidate desktop dependencies" >&2; exit 1; }
