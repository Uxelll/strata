# StrataOS Package Derivations (`strata-cli`, `strata-themes-pack`, `strata-wallpapers`).
{ pkgs }:

let
  inherit (pkgs) lib;
  assets = import ../modules/design/assets.nix { inherit lib; };

  cliSrc = builtins.path {
    path = ../crates/strata-cli;
    name = "strata-cli-src";
  };

  manifestExample = builtins.path {
    path = ../manifest.example.json;
    name = "manifest.example.json";
  };

  specTsv = builtins.path {
    path = ../scripts/spec.tsv;
    name = "spec.tsv";
  };

  genAssetsSh = builtins.path {
    path = ../scripts/gen-assets.sh;
    name = "gen-assets.sh";
  };

  strata-cli = pkgs.runCommandCC "strata-cli-2.0.0" {
    nativeBuildInputs = [ pkgs.rustc pkgs.coreutils pkgs.gawk pkgs.gnugrep ];
    meta = {
      description = "StrataOS Native Rust Control Plane, Installer, and Theme Engine";
      mainProgram = "strata";
      license = lib.licenses.mit;
      platforms = lib.platforms.linux;
    };
  } ''
    mkdir -p work/crates/strata-cli
    cp -r ${cliSrc}/* work/crates/strata-cli/
    cp ${manifestExample} work/manifest.example.json

    mkdir -p "$out/bin"
    cd work/crates/strata-cli

    rustc --edition 2021 --crate-type=rlib --crate-name=strata_cli -C opt-level=3 -D warnings \
      src/lib.rs -o libstrata_cli.rlib

    rustc --edition 2021 -C opt-level=3 -D warnings \
      src/bin/strata.rs --extern strata_cli=libstrata_cli.rlib -o "$out/bin/strata"

    rustc --edition 2021 -C opt-level=3 -D warnings \
      src/bin/strata-install.rs --extern strata_cli=libstrata_cli.rlib -o "$out/bin/strata-install"

    rustc --edition 2021 -C opt-level=3 -D warnings \
      src/bin/strata-theme.rs --extern strata_cli=libstrata_cli.rlib -o "$out/bin/strata-theme"

    bash ${genAssetsSh} ${specTsv} assets_out

    mkdir -p "$out/share/man/man1"
    cp assets_out/man/man1/*.1 "$out/share/man/man1/"

    mkdir -p "$out/share/bash-completion/completions"
    cp assets_out/completions/bash/strata "$out/share/bash-completion/completions/strata"

    mkdir -p "$out/share/zsh/site-functions"
    cp assets_out/completions/zsh/_strata "$out/share/zsh/site-functions/_strata"

    mkdir -p "$out/share/fish/vendor_completions.d"
    cp assets_out/completions/fish/strata.fish "$out/share/fish/vendor_completions.d/strata.fish"
  '';

  themeCommands = lib.concatStringsSep "\n" (lib.mapAttrsToList (id: t: ''
    mkdir -p "$out/share/strata/themes/${id}"
    cp ${pkgs.writeText "${id}.colors" t.kdeColors} "$out/share/color-schemes/${id}.colors"
    cp ${pkgs.writeText "${id}.colors" t.kdeColors} "$out/share/strata/themes/${id}/kde.colors"
    cp ${pkgs.writeText "${id}-gtk.css" t.gtkCss} "$out/share/strata/themes/${id}/gtk.css"
    cp ${pkgs.writeText "${id}-kitty.conf" t.kittyConf} "$out/share/strata/themes/${id}/kitty.conf"
    cp ${pkgs.writeText "${id}-btop.theme" t.btopTheme} "$out/share/strata/themes/${id}/btop.theme"
    cp ${pkgs.writeText "${id}-nvim.lua" t.nvimLua} "$out/share/strata/themes/${id}/nvim.lua"
    cp ${pkgs.writeText "${id}-wallpaper.svg" t.wallpaperSvg} "$out/share/strata/themes/${id}/wallpaper.svg"
    cp ${pkgs.writeText "${id}-wallpaper.svg" t.wallpaperSvg} "$out/share/wallpapers/StrataOS/contents/images/${id}.svg"
  '') assets.byTheme);

  strata-themes-pack = pkgs.runCommandLocal "strata-themes-pack-2.0.0" { } ''
    mkdir -p "$out/share/color-schemes"
    mkdir -p "$out/share/strata/themes"
    mkdir -p "$out/share/wallpapers/StrataOS/contents/images"
    cp ${pkgs.writeText "themes.json" assets.themesJson} "$out/share/strata/themes/themes.json"
    ${themeCommands}
  '';

  strata-wallpapers = pkgs.runCommandLocal "strata-wallpapers-2.0.0" { } (
    ''
      mkdir -p "$out/share/wallpapers/StrataOS"
    '' + lib.concatStringsSep "\n" (lib.mapAttrsToList (id: t: ''
      cp ${pkgs.writeText "${id}-wallpaper.svg" t.wallpaperSvg} "$out/share/wallpapers/StrataOS/${id}.svg"
    '') assets.byTheme)
  );
in
{
  inherit strata-cli strata-themes-pack strata-wallpapers;
  default = strata-cli;
}
