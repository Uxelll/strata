# StrataOS Desktop Application, Core/Helper Crates, ShellCheck, Rust Tests, and Bundle Verification Check.
{ pkgs, diskoPkg ? null }:

let
  inherit (pkgs) lib;
  contract = import ../modules/contract.nix;
  assets = import ../modules/design/assets.nix { inherit lib; };
  strataPkgs = import ../nix/packages.nix { inherit pkgs diskoPkg; };
  strataDesktop = strataPkgs.strata-desktop;
  strataPrivHelper = strataPkgs.strata-priv-helper;

  contractJson = pkgs.writeText "strata-contract.json" (builtins.toJSON contract);
  themesJson = pkgs.writeText "strata-themes.json" assets.themesJson;

  cratesSrc = builtins.path {
    path = ../crates;
    name = "strata-crates-src";
  };
  manifestExample = builtins.path {
    path = ../manifest.example.json;
    name = "manifest.example.json";
  };
  installSh = builtins.path {
    path = ../install.sh;
    name = "install.sh";
  };
  benchSh = builtins.path {
    path = ../scripts/bench.sh;
    name = "bench.sh";
  };
in
pkgs.runCommandCC "check-strata-app" {
  nativeBuildInputs = [
    pkgs.rustc
    pkgs.shellcheck
    pkgs.mkpasswd
    pkgs.util-linux
    pkgs.coreutils
    pkgs.glibc.bin
  ];
  STRATA_MKPASSWD_BIN = "${pkgs.mkpasswd}/bin/mkpasswd";
  STRATA_CONTRACT_JSON = "${contractJson}";
  STRATA_THEMES_JSON = "${themesJson}";
  STRATA_MANIFEST_EXAMPLE_JSON = "${manifestExample}";
} ''
  set -euo pipefail

  echo ":: 1. Running ShellCheck on StrataOS shell scripts..."
  shellcheck ${installSh} ${benchSh}

  echo ":: 2. Compiling & executing Rust tests across strata-core, strata-priv-helper, and strata-desktop..."
  mkdir -p work/crates
  cp -r ${cratesSrc}/* work/crates/

  rustc --edition 2021 -D warnings --test --crate-name=strata_core \
    work/crates/strata-core/src/lib.rs -o work/core_tests
  ./work/core_tests

  rustc --edition 2021 --crate-type=rlib --crate-name=strata_core -D warnings \
    work/crates/strata-core/src/lib.rs -o work/libstrata_core.rlib

  rustc --edition 2021 -D warnings --test --crate-name=strata_priv_helper \
    --extern strata_core=work/libstrata_core.rlib \
    work/crates/strata-priv-helper/src/main.rs -o work/priv_helper_tests
  ./work/priv_helper_tests

  rustc --edition 2021 -D warnings --test --crate-name=strata_desktop \
    -L ${pkgs.gtk4}/lib -L ${pkgs.glib.out}/lib \
    -Clink-arg=-Wl,-rpath,${pkgs.gtk4}/lib:${pkgs.glib.out}/lib \
    --extern strata_core=work/libstrata_core.rlib \
    work/crates/strata-desktop/src/lib.rs -o work/desktop_tests
  ./work/desktop_tests

  echo ":: 3. Verifying privilege boundary (strata-priv-helper must have ZERO GTK/GLib linkage)..."
  test -x "${strataDesktop}/bin/strata-desktop"
  test -x "${strataPrivHelper}/bin/strata-priv-helper"
  test ! -e "${strataDesktop}/bin/strata-priv-helper"
  test ! -e "${strataDesktop}/share/polkit-1/actions/org.strataos.desktop.policy"
  LDD_OUT="$(ldd "${strataPrivHelper}/bin/strata-priv-helper")"
  if echo "$LDD_OUT" | grep -E 'libgtk|libglib|libgio|libgobject'; then
    echo "FAIL: strata-priv-helper unexpectedly links GUI libraries!" >&2
    exit 1
  fi

  echo ":: 4. Verifying strata-desktop self-test, launchers, icons & Polkit policy..."
  mkdir -p tmp_home tmp_flake
  cp ${manifestExample} tmp_flake/manifest.json
  STRATA_SELF_TEST=1 HOME="$PWD/tmp_home" STRATA_FLAKE_DIR="$PWD/tmp_flake" "${strataDesktop}/bin/strata-desktop"

  test -s "${strataDesktop}/share/applications/strata-desktop.desktop"
  test -s "${strataDesktop}/share/applications/strata-installer.desktop"
  test -s "${strataDesktop}/share/icons/hicolor/scalable/apps/strata-desktop.svg"
  test -s "${strataDesktop}/share/icons/hicolor/scalable/apps/strata-installer.svg"
  test -s "${strataPrivHelper}/share/polkit-1/actions/org.strataos.desktop.policy"
  grep -q "/run/current-system/sw/bin/strata-priv-helper" "${strataPrivHelper}/share/polkit-1/actions/org.strataos.desktop.policy"
  grep -q '<annotate key="org.freedesktop.policykit.exec.allow_gui">false</annotate>' "${strataPrivHelper}/share/polkit-1/actions/org.strataos.desktop.policy"

  echo "PASS: All StrataOS core, priv-helper, desktop, lint, linkage, and packaging checks passed." > "$out"
''
