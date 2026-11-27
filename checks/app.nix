# StrataOS Desktop Application, Core/Helper Crates, ShellCheck, Rust Tests, and Bundle Verification Check.
{ pkgs, diskoPkg ? null }:

let
  strataPkgs = import ../nix/packages.nix { inherit pkgs diskoPkg; };
  strataDesktop = strataPkgs.strata-desktop;
  strataDesktopTested = strataDesktop.overrideAttrs (_: {
    doCheck = true;
  });
  strataPrivHelper = strataPkgs.strata-priv-helper;
  strataPrivHelperTested = strataPrivHelper.overrideAttrs (_: {
    doCheck = true;
  });
  strataWatch = strataPkgs.strata-watch;
  strataWatchTested = strataWatch.overrideAttrs (_: {
    doCheck = true;
  });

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
pkgs.runCommandLocal "check-strata-app" {
  nativeBuildInputs = [
    pkgs.shellcheck
    pkgs.coreutils
    pkgs.glibc.bin
    pkgs.gnugrep
  ];
} ''
  set -euo pipefail

  echo ":: 1. Running ShellCheck on StrataOS shell scripts..."
  shellcheck ${installSh} ${benchSh}

  echo ":: 2. Verifying Cargo unit-tested strata-core, strata-priv-helper, strata-watch, and strata-desktop outputs..."
  test -x "${strataPrivHelperTested}/bin/strata-priv-helper"
  test -x "${strataWatchTested}/bin/strata-watch"
  test -x "${strataDesktopTested}/bin/strata-desktop"
  test -x "${strataDesktop}/bin/strata-desktop"
  test -x "${strataPrivHelper}/bin/strata-priv-helper"
  test -x "${strataWatch}/bin/strata-watch"
  test ! -e "${strataDesktop}/bin/strata-priv-helper"
  test ! -e "${strataDesktop}/share/polkit-1/actions/org.strataos.desktop.policy"

  echo ":: 3. Verifying privilege boundary & zero GTK/GLib/GUI linkage..."
  HELPER_LDD="$(ldd "${strataPrivHelper}/bin/strata-priv-helper")"
  if echo "$HELPER_LDD" | grep -E 'libgtk|libglib|libgio|libgobject|libwayland|libxcb|libX11|libvulkan'; then
    echo "FAIL: strata-priv-helper unexpectedly links GUI/display libraries!" >&2
    exit 1
  fi

  WATCH_LDD="$(ldd "${strataWatch}/bin/strata-watch")"
  if echo "$WATCH_LDD" | grep -E 'libgtk|libglib|libgio|libgobject|libwayland|libxcb|libX11|libvulkan'; then
    echo "FAIL: strata-watch unexpectedly links GUI/display libraries!" >&2
    exit 1
  fi
  "${strataWatch}/bin/strata-watch" self-test

  DESKTOP_BIN="${strataDesktop}/bin/.strata-desktop-wrapped"
  test -x "$DESKTOP_BIN"
  DESKTOP_LDD="$(ldd "$DESKTOP_BIN")"
  if echo "$DESKTOP_LDD" | grep -E 'libgtk-4|libgtk-3|libglib-2\.0|libgio-2\.0|libgobject-2\.0'; then
    echo "FAIL: GPUI strata-desktop unexpectedly links GTK/GLib libraries!" >&2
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
