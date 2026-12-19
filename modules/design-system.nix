# StrataOS Design System Module: Pure-Nix Zero-IFD Multi-Toolkit Theme Synthesis
# and Two-Tier XDG Seed Materialization.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;
  assets = import ./design/assets.nix { inherit lib; };

  activeId = cfg.theme.palette;
  activeTheme = assets.themes.${activeId};
  activeAssets = assets.byTheme.${activeId};
  isLight = activeTheme.mode == "light";

  strataThemesPack = assets.mkThemesPack pkgs;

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
  '' + lib.optionalString cfg.desktop.nightLight.enable ''

    [NightColor]
    Active=true
    Mode=Times
    NightTemperature=${toString cfg.desktop.nightLight.temperature}
  '';

  # Single canonical Tier-2 user seed table: drives both strata-user-seeds and /etc/xdg/strata/seeds.json.
  userSeeds = [
    { target = ".config/kdeglobals"; source = "$THEME_DIR/kde.colors"; }
    { target = ".config/kwinrc"; source = "${pkgs.writeText "kwinrc-seed" kwinrcSeed}"; }
    { target = ".config/gtk-3.0/settings.ini"; source = "/etc/xdg/gtk-3.0/settings.ini"; }
    { target = ".config/gtk-3.0/gtk.css"; source = "$THEME_DIR/gtk.css"; }
    { target = ".config/gtk-4.0/settings.ini"; source = "/etc/xdg/gtk-4.0/settings.ini"; }
    { target = ".config/gtk-4.0/gtk.css"; source = "$THEME_DIR/gtk.css"; }
    { target = ".config/kitty/kitty.conf"; source = "/etc/xdg/kitty/kitty.conf"; }
    { target = ".config/kitty/current-theme.conf"; source = "$THEME_DIR/kitty.conf"; }
    { target = ".config/btop/themes/${activeId}.theme"; source = "$THEME_DIR/btop.theme"; }
    { target = ".config/nvim/colors/strata-current.lua"; source = "$THEME_DIR/nvim.lua"; }
    { target = ".config/nvim/init.lua"; source = "$THEME_DIR/nvim.lua"; }
    { target = ".config/mpv/mpv.conf"; source = "${pkgs.writeText "mpv.conf" mpvConf}"; }
    { target = ".config/fastfetch/config.jsonc"; source = "${pkgs.writeText "fastfetch.jsonc" fastfetchConf}"; }
  ];

  allThemeIdsPattern = lib.concatStringsSep "|" (builtins.attrNames assets.themes);
  lightThemeIdsPattern = lib.concatStringsSep "|" (
    builtins.attrNames (lib.filterAttrs (_: t: t.mode == "light") assets.themes)
  );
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
      "xdg/strata/seeds.json".text = builtins.toJSON (map (s: { inherit (s) target; }) userSeeds);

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

        ${lib.concatMapStringsSep "\n        " (s: ''seed_if_missing "${s.target}" "${s.source}"'') userSeeds}
      '';
    };

    # ── Plasma Session Theme & Wallpaper Sync (Respects Runtime Theme Choice) ─
    systemd.user.services.strata-plasma-theme-sync = lib.mkIf (cfg.desktop.enable && cfg.desktop.environment == "plasma") {
      description = "StrataOS KDE Plasma Theme & Wallpaper Synchronizer";
      wantedBy = [ "plasma-workspace.target" ];
      after = [ "plasma-plasmashell.service" "strata-user-seeds.service" ];
      path = [ pkgs.kdePackages.plasma-workspace pkgs.systemd pkgs.jq ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
      };
      script = ''
        set -eu
        THEME_ID="${activeId}"
        if [ -f "$HOME/.config/strata/current-theme" ]; then
          SAVED_ID="$(tr -d ' \t\r\n' < "$HOME/.config/strata/current-theme")"
          case "$SAVED_ID" in
            ${allThemeIdsPattern})
              THEME_ID="$SAVED_ID"
              ;;
          esac
        fi

        case "$THEME_ID" in
          ${lightThemeIdsPattern}) PLASMA_THEME="breeze-light" ;;
          *) PLASMA_THEME="breeze-dark" ;;
        esac

        THEME_DIR="/run/current-system/sw/share/strata/themes/$THEME_ID"
        [ -d "$THEME_DIR" ] || THEME_DIR="${strataThemesPack}/share/strata/themes/$THEME_ID"

        WALLPAPER="$THEME_DIR/wallpaper.svg"
        [ -f "$WALLPAPER" ] || WALLPAPER="/run/current-system/sw/share/wallpapers/StrataOS/contents/images/$THEME_ID.svg"
        plasma-apply-colorscheme "$THEME_ID" 2>/dev/null || true
        plasma-apply-desktoptheme "$PLASMA_THEME" 2>/dev/null || true

        # Plasma can report success before any desktop exists. Check screen
        # zero after applying to all desktops, including on retry.
        for attempt in {1..15}; do
          plasma-apply-wallpaperimage "$WALLPAPER" || true
          sleep 1
          if busctl --user --timeout=2s --json=short call org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell wallpaper u 0 |
            jq -e --arg image "file://$WALLPAPER" '.data[0].Image.data == $image' >/dev/null; then
            exit 0
          fi
        done
        echo "Plasma did not confirm wallpaper $WALLPAPER" >&2
        exit 1
      '';
    };
  };
}
