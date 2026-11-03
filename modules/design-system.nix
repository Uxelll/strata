# StrataOS Design System Module: Pure-Nix Zero-IFD Multi-Toolkit Theme Synthesis
# and Two-Tier XDG Seed Materialization.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;
  assets = import ./design/assets.nix { inherit lib; };
  seedsList = import ./design/seeds.nix;
  seedsJson = builtins.toJSON seedsList;

  activeId = cfg.theme.palette;
  activeTheme = assets.themes.${activeId};
  activeAssets = assets.byTheme.${activeId};
  isLight = activeTheme.mode == "light";

  themeDirs = lib.concatStringsSep "\n" (lib.mapAttrsToList (id: t: ''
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

  strataThemesPack = pkgs.runCommandLocal "strata-themes-pack" { } ''
    mkdir -p "$out/share/color-schemes"
    mkdir -p "$out/share/strata/themes"
    mkdir -p "$out/share/wallpapers/StrataOS/contents/images"
    cp ${pkgs.writeText "themes.json" assets.themesJson} "$out/share/strata/themes/themes.json"
    ${themeDirs}
  '';

  gtkSettingsIni = ''
    [Settings]
    gtk-application-prefer-dark-theme=${if isLight then "0" else "1"}
    gtk-theme-name=${if isLight then "Breeze" else "Breeze-Dark"}
    gtk-icon-theme-name=${if isLight then "breeze" else "breeze-dark"}
    gtk-cursor-theme-name=breeze_cursors
    gtk-cursor-theme-size=24
    gtk-font-name=Inter, 10
    gtk-enable-animations=${if cfg.desktop.profile == "reduced-motion" then "0" else "1"}
  '';

  kittyBaseConf = ''
    font_family      JetBrainsMono Nerd Font
    bold_font        auto
    italic_font      auto
    bold_italic_font auto
    font_size        11.0
    cursor_shape     beam
    window_padding_width 10
    confirm_os_window_close 0
    enable_audio_bell no
    scrollback_lines 10000
    include current-theme.conf
  '';

  mpvConf = ''
    vo=gpu-next
    hwdec=auto-safe
    profile=high-quality
    keep-open=yes
    save-position-on-quit=yes
    osc=yes
  '';

  fastfetchConf = builtins.toJSON {
    "$schema" = "https://github.com/fastfetch-cli/fastfetch/raw/dev/doc/json_schema.json";
    modules = [
      "title"
      "separator"
      "os"
      "kernel"
      "uptime"
      "packages"
      "shell"
      "display"
      "de"
      "wm"
      "theme"
      "terminal"
      "cpu"
      "gpu"
      "memory"
      "disk"
      "break"
      "colors"
    ];
  };

  kwinrcSeed = ''
    [Compositing]
    Backend=OpenGL
    LatencyPolicy=Medium

    [KDE]
    AnimationDurationFactor=${if cfg.desktop.profile == "reduced-motion" then "0" else "0.5"}

    [Wayland]
    EnablePrimarySelection=true
  '';
in
{
  config = {
    environment.systemPackages = [ strataThemesPack ];
    environment.pathsToLink = [
      "/share/color-schemes"
      "/share/strata"
      "/share/wallpapers"
    ];

    # ── Tier 1: Declarative System-Wide `/etc/xdg` Layer ────────────────────
    environment.etc = {
      "xdg/strata/current-theme".text = "${activeId}\n";
      "xdg/strata/themes.json".text = assets.themesJson;
      "xdg/strata/seeds.json".text = seedsJson;

      "xdg/gtk-3.0/settings.ini".text = gtkSettingsIni;
      "xdg/gtk-3.0/gtk.css".text = activeAssets.gtkCss;
      "xdg/gtk-4.0/settings.ini".text = gtkSettingsIni;
      "xdg/gtk-4.0/gtk.css".text = activeAssets.gtkCss;

      "xdg/kitty/kitty.conf".text = kittyBaseConf;
      "xdg/kitty/current-theme.conf".text = activeAssets.kittyConf;

      "xdg/btop/themes/${activeId}.theme".text = activeAssets.btopTheme;
    };

    # ── dconf Portal Color-Scheme & Typography Database ─────────────────────
    programs.dconf = lib.mkIf cfg.desktop.enable {
      enable = true;
      profiles.user.databases = [
        {
          settings = {
            "org/gnome/desktop/interface" = {
              color-scheme = if isLight then "prefer-light" else "prefer-dark";
              gtk-theme = if isLight then "Breeze" else "Breeze-Dark";
              icon-theme = if isLight then "breeze" else "breeze-dark";
              cursor-theme = "breeze_cursors";
              font-name = "Inter 10";
              document-font-name = "Inter 10";
              monospace-font-name = "JetBrainsMono Nerd Font 10";
              enable-animations = cfg.desktop.profile != "reduced-motion";
            };
          };
        }
      ];
    };

    # ── Tier 2: Idempotent User Seed Materializer (`strata-user-seeds`) ─────
    systemd.user.services.strata-user-seeds = lib.mkIf cfg.desktop.enable {
      description = "StrataOS Idempotent User Configuration & Theme Seed Materializer";
      wantedBy = [ "default.target" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
      };
      script = ''
        set -eu
        THEME_ID="${activeId}"
        THEME_DIR="/run/current-system/sw/share/strata/themes/$THEME_ID"
        [ -d "$THEME_DIR" ] || THEME_DIR="${strataThemesPack}/share/strata/themes/$THEME_ID"

        seed_if_missing() {
          target="$HOME/$1"
          src="$2"
          if [ ! -e "$target" ]; then
            mkdir -p "$(dirname "$target")"
            cp "$src" "$target"
            chmod 0644 "$target"
          fi
        }

        mkdir -p "$HOME/.config/strata"
        if [ ! -f "$HOME/.config/strata/current-theme" ]; then
          printf '%s\n' "$THEME_ID" > "$HOME/.config/strata/current-theme"
        fi

        seed_if_missing ".config/kdeglobals" "$THEME_DIR/kde.colors"
        seed_if_missing ".config/kwinrc" "${pkgs.writeText "kwinrc-seed" kwinrcSeed}"
        seed_if_missing ".config/gtk-3.0/settings.ini" "/etc/xdg/gtk-3.0/settings.ini"
        seed_if_missing ".config/gtk-3.0/gtk.css" "$THEME_DIR/gtk.css"
        seed_if_missing ".config/gtk-4.0/settings.ini" "/etc/xdg/gtk-4.0/settings.ini"
        seed_if_missing ".config/gtk-4.0/gtk.css" "$THEME_DIR/gtk.css"
        seed_if_missing ".config/kitty/kitty.conf" "/etc/xdg/kitty/kitty.conf"
        seed_if_missing ".config/kitty/current-theme.conf" "$THEME_DIR/kitty.conf"
        seed_if_missing ".config/btop/themes/$THEME_ID.theme" "$THEME_DIR/btop.theme"
        seed_if_missing ".config/nvim/init.lua" "$THEME_DIR/nvim.lua"
        seed_if_missing ".config/mpv/mpv.conf" "${pkgs.writeText "mpv.conf" mpvConf}"
        seed_if_missing ".config/fastfetch/config.jsonc" "${pkgs.writeText "fastfetch.jsonc" fastfetchConf}"
      '';
    };
  };
}
