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
  isPlasma = cfg.desktop.environment == "plasma";

  # Breeze GTK/icon/cursor themes ship with the Plasma 6 module. GNOME profiles
  # only include Adwaita, so referring to Breeze there leaves Mutter with no
  # cursor theme (it renders a square placeholder) and GTK with missing icons.
  gtkThemeName = if isPlasma then (if isLight then "Breeze" else "Breeze-Dark") else "Adwaita";
  gtkIconThemeName = if isPlasma then (if isLight then "breeze" else "breeze-dark") else "Adwaita";
  gtkCursorThemeName = if isPlasma then "breeze_cursors" else "Adwaita";
  # Plasma consumes full Base24 GTK CSS; GNOME keeps stock Adwaita surfaces and
  # receives only accent and semantic color overrides.
  gtkCssAsset = if isPlasma then "gtk.css" else "gnome-gtk.css";
  activeGtkCss = if isPlasma then activeAssets.gtkCss else activeAssets.gnomeGtkCss;
  uiFont = if isPlasma then "Inter" else "Adwaita Sans";
  uiMonoFont = if isPlasma then "JetBrainsMono Nerd Font" else "Adwaita Mono";

  gnomeAccent = {
    "origin-stone" = "teal";
    "origin-linen" = "blue";
    "obsidian-cyan" = "teal";
    "nordic-aurora" = "teal";
    "carbon-violet" = "purple";
    "evergreen-mist" = "green";
    "titanium-amber" = "orange";
    "alabaster-ink" = "blue";
    "solar-parchment" = "purple";
    "ember-rose" = "pink";
    "midnight-tide" = "blue";
    "sage-paper" = "green";
    "apricot-clay" = "orange";
  }.${activeId} or "blue";

  strataThemesPack = assets.mkThemesPack pkgs;

  gtkSettingsIni = ''
    [Settings]
    gtk-application-prefer-dark-theme=${if isLight then "0" else "1"}
    gtk-theme-name=${gtkThemeName}
    gtk-icon-theme-name=${gtkIconThemeName}
    gtk-cursor-theme-name=${gtkCursorThemeName}
    gtk-cursor-theme-size=24
    gtk-font-name=${uiFont}, 11
    gtk-enable-animations=${if cfg.desktop.profile == "reduced-motion" then "0" else "1"}
  '';

  # Batteries-included terminal defaults: tabs, splits, shell integration,
  # scrollback pager, hints, notifications and safe clipboard/paste behavior
  # all work out of the box. Motion follows the desktop reduced-motion profile.
  kittyBaseConf = ''
    # Typography & cursor
    font_family      JetBrainsMono Nerd Font
    bold_font        auto
    italic_font      auto
    bold_italic_font auto
    font_size        11.0
    disable_ligatures never
    cursor_shape     beam
    cursor_shape_unfocused hollow
    cursor_trail     ${if cfg.desktop.profile == "reduced-motion" then "0" else "300"}

    # Windows, splits & scrollback
    enabled_layouts  splits,stack,tall,grid
    placement_strategy center
    window_padding_width 12 14
    window_border_width 1pt
    draw_minimal_borders yes
    confirm_os_window_close 0
    scrollback_lines 50000
    scrollback_pager_history_size 64

    # Tabs & tab bar
    tab_bar_edge     bottom
    tab_bar_style    powerline
    tab_powerline_style slanted
    tab_bar_align    left
    tab_bar_min_tabs 2
    tab_bar_margin_width 6
    tab_bar_margin_height 4 0
    tab_bar_show_new_tab_button yes
    active_tab_font_style bold
    inactive_tab_font_style normal
    tab_title_template "{index}: {fmt.fg.red}{bell_symbol}{activity_symbol}{secure_input_symbol}{fmt.fg.tab}{tab.last_focused_progress_percent}{title}"
    tab_switch_strategy previous

    # Shell integration, notifications & bell
    shell_integration enabled
    notify_on_cmd_finish unfocused
    enable_audio_bell no
    bell_on_tab yes
    window_alert_on_bell yes
    visual_bell_duration ${if cfg.desktop.profile == "reduced-motion" then "0.0" else "0.12"}

    # Selection, clipboard, links & hints
    strip_trailing_spaces smart
    clipboard_control write-clipboard write-primary read-clipboard-ask read-primary-ask
    paste_actions quote-urls-at-prompt,confirm
    url_style curly
    underline_hyperlinks hover
    show_hyperlink_targets ctrl
    detect_urls yes
    open_url_with default

    # New tabs/windows open in the active directory; copy last command output.
    map kitty_mod+t new_tab_with_cwd
    map kitty_mod+enter new_window_with_cwd
    map kitty_mod+n new_os_window_with_cwd
    map kitty_mod+alt+c copy_last_command_output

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
    { target = ".config/gtk-3.0/gtk.css"; source = "$THEME_DIR/${gtkCssAsset}"; }
    { target = ".config/gtk-4.0/settings.ini"; source = "/etc/xdg/gtk-4.0/settings.ini"; }
    { target = ".config/gtk-4.0/gtk.css"; source = "$THEME_DIR/${gtkCssAsset}"; }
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
      "xdg/gtk-3.0/gtk.css".text = activeGtkCss;
      "xdg/gtk-4.0/settings.ini".text = gtkSettingsIni;
      "xdg/gtk-4.0/gtk.css".text = activeGtkCss;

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
              accent-color = gnomeAccent;
              gtk-theme = gtkThemeName;
              icon-theme = gtkIconThemeName;
              cursor-theme = gtkCursorThemeName;
              font-name = "${uiFont} 11";
              document-font-name = "${uiFont} 11";
              monospace-font-name = "${uiMonoFont} 11";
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
      path = [ pkgs.gnused pkgs.diffutils ];
      script = ''
        set -eu
        THEME_ID="${activeId}"
        THEME_DIR="/run/current-system/sw/share/strata/themes/$THEME_ID"
        [ -d "$THEME_DIR" ] || THEME_DIR="${strataThemesPack}/share/strata/themes/$THEME_ID"

        seed_if_missing() {
          target="$HOME/$1"
          src="$2"
          if [ ! -e "$target" ] && [ ! -L "$target" ]; then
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

        # Match the entire old seed, including its light/dark and motion choices.
        # Once migrated, subsequent logins must respect a switch back to Breeze.
        marker="$HOME/.config/strata/gtk-adwaita-v1"
        if [ "${cfg.desktop.environment}" = "gnome" ] && [ ! -e "$marker" ]; then
          for target in "$HOME/.config/gtk-3.0/settings.ini" "$HOME/.config/gtk-4.0/settings.ini"; do
            [ -f "$target" ] && [ ! -L "$target" ] || continue
            for legacy in ${lib.concatMapStringsSep " " (v: toString (pkgs.writeText "legacy-gtk.ini" ''
              [Settings]
              gtk-application-prefer-dark-theme=${v.dark}
              gtk-theme-name=${if v.dark == "1" then "Breeze-Dark" else "Breeze"}
              gtk-icon-theme-name=${if v.dark == "1" then "breeze-dark" else "breeze"}
              gtk-cursor-theme-name=breeze_cursors
              gtk-cursor-theme-size=24
              gtk-font-name=Inter, 10
              gtk-enable-animations=${v.motion}
            '')) (lib.cartesianProduct { dark = [ "0" "1" ]; motion = [ "0" "1" ]; })}; do
              if cmp -s "$legacy" "$target"; then
                sed -i -E 's/^(gtk-(icon-|cursor-)?theme-name)=.*/\1=Adwaita/' "$target"
                break
              else
                [ "$?" = 1 ] || exit 1
              fi
            done
          done
          touch "$marker"
        fi

        # Match the user's actual palette, which may differ from the system one.
        marker="$HOME/.config/strata/gtk-accent-v1"
        if [ "${cfg.desktop.environment}" = "gnome" ] && [ ! -e "$marker" ]; then
          for target in "$HOME/.config/gtk-3.0/gtk.css" "$HOME/.config/gtk-4.0/gtk.css"; do
            [ -f "$target" ] && [ ! -L "$target" ] || continue
            for palette in ${strataThemesPack}/share/strata/themes/*/; do
              if cmp -s "$palette/gtk.css" "$target"; then
                tmp=$(mktemp "$target.XXXXXX")
                trap 'rm -f "$tmp"' EXIT
                cat "$palette/gnome-gtk.css" > "$tmp"
                chmod --reference="$target" "$tmp"
                mv -T "$tmp" "$target"
                trap - EXIT
                break
              else
                [ "$?" = 1 ] || exit 1
              fi
            done
          done
          touch "$marker"
        fi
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
