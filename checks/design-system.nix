# WCAG 2.1 AA/AAA Contrast, Perceptual Hue Separation, and Multi-Toolkit Asset Audit Check.
{ lib, strataLib, pkgs }:

let
  strataPkgs = import ../nix/packages.nix { inherit pkgs; };
  themesPack = strataPkgs.strata-themes-pack;
  auditScript = builtins.path {
    path = ../scripts/design-audit.py;
    name = "design-audit.py";
  };
  auditInputJson = pkgs.writeText "strata-design-audit-input.json" (builtins.toJSON {
    families = strataLib.palettePool.families;
    neutrals = strataLib.palettePool.neutrals;
    themes = strataLib.themes;
  });
  palettes = strataLib.contract.palettes;
in
pkgs.runCommandLocal "check-strata-design-system" {
  nativeBuildInputs = [ pkgs.python3 ];
} ''
  set -euo pipefail

  echo ":: Running WCAG 2.1 AA/AAA & Perceptual Hue Audit..."
  python3 ${auditScript} ${auditInputJson}

  echo ":: Verifying compiled toolkit assets for all 7 palettes..."
  for id in ${lib.concatStringsSep " " palettes}; do
    dir="${themesPack}/share/strata/themes/$id"
    for f in kde.colors gtk.css kitty.conf btop.theme nvim.lua wallpaper.svg; do
      if [ ! -s "$dir/$f" ]; then
        echo "FAIL: missing or empty asset $dir/$f" >&2
        exit 1
      fi
    done
  done

  echo "PASS: StrataOS Design System & WCAG 2.1 audit verified." > "$out"
''
