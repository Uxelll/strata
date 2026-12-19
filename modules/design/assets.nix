# Pure-Nix Design Asset Compiler for StrataOS (Zero Import-From-Derivation).
# Deterministically compiles all StrataOS palettes into:
#   - KDE Plasma 6 .colors schemes ($out/colors/<slug>.colors)
#   - GTK 3 & GTK 4 CSS palettes ($out/gtk/<name>.css)
#   - Kitty terminal palettes ($out/kitty/<name>.conf)
#   - btop++ system monitor themes ($out/btop/<name>.theme)
#   - Neovim Lua colorschemes ($out/nvim/<name>.lua)
#   - 4K Architectural Vector Wallpapers ($out/wallpapers/<name>.svg)
#   - Metadata index ($out/themes.json) for `strata-desktop`
{ lib, themes ? import ./themes.nix }:

let
  hexDigit = c: {
    "0" = 0; "1" = 1; "2" = 2; "3" = 3; "4" = 4; "5" = 5; "6" = 6; "7" = 7;
    "8" = 8; "9" = 9; "a" = 10; "b" = 11; "c" = 12; "d" = 13; "e" = 14; "f" = 15;
  }.${c};

  hexVal = s:
    16 * hexDigit (builtins.substring 0 1 s)
    + hexDigit (builtins.substring 1 1 s);

  rgb = hex:
    let s = lib.removePrefix "#" hex;
    in "${toString (hexVal (builtins.substring 0 2 s))},${toString (hexVal (builtins.substring 2 2 s))},${toString (hexVal (builtins.substring 4 2 s))}";

  c = theme: slot: theme.${slot};

  kdeColorScheme = theme:
    let
      primary = theme.primary or (c theme "base0D");
      normal = {
        BackgroundNormal = rgb (c theme "base00");
        BackgroundAlternate = rgb (c theme "base01");
        DecorationFocus = rgb primary;
        DecorationHover = rgb (c theme "base0C");
        ForegroundNormal = rgb (c theme "base05");
        ForegroundActive = rgb (c theme "base06");
        ForegroundInactive = rgb (c theme "base03");
        ForegroundLink = rgb primary;
        ForegroundVisited = rgb (c theme "base0E");
        ForegroundNegative = rgb (c theme "base08");
        ForegroundNeutral = rgb (c theme "base0A");
        ForegroundPositive = rgb (c theme "base0B");
      };
      selection = normal // {
        BackgroundNormal = rgb primary;
        BackgroundAlternate = rgb (c theme "base02");
        ForegroundNormal = rgb (c theme "base00");
        ForegroundActive = rgb (c theme "base00");
        ForegroundInactive = rgb (c theme "base00");
        ForegroundLink = rgb (c theme "base00");
        ForegroundVisited = rgb (c theme "base00");
      };
      section = name: attrs:
        "[${name}]\n" + lib.concatStringsSep "\n" (lib.mapAttrsToList (k: v: "${k}=${v}") attrs);
    in
    lib.concatStringsSep "\n" [
      "[ColorEffects:Disabled]\nColorAmount=0\nColorEffect=0\nContrastAmount=0.5\nContrastEffect=1\nIntensityAmount=0\nIntensityEffect=0"
      "[ColorEffects:Inactive]\nColorAmount=0\nColorEffect=0\nContrastAmount=0.5\nContrastEffect=1\nIntensityAmount=0\nIntensityEffect=0"
      (section "Colors:Button" normal)
      (section "Colors:Complementary" normal)
      (section "Colors:Selection" selection)
      (section "Colors:Tooltip" normal)
      (section "Colors:View" normal)
      (section "Colors:Window" normal)
      "[General]\nColorScheme=${theme.id}\nName=${theme.scheme}\nAccentColor=${rgb primary}\nLastUsedCustomAccentColor=${rgb primary}"
      "[KDE]\nwidgetStyle=Breeze"
      (section "WM" {
        activeBlend = rgb primary;
        activeBackground = rgb (c theme "base00");
        activeForeground = rgb (c theme "base05");
        inactiveBlend = rgb (c theme "base03");
        inactiveBackground = rgb (c theme "base10");
        inactiveForeground = rgb (c theme "base03");
      })
    ];

  gtkCss = theme:
    let
      primary = theme.primary or (c theme "base0D");
    in ''
    /* StrataOS Generated GTK-3 / GTK-4 Theme: ${theme.scheme} (${theme.polarity}) */
    @define-color window_bg_color ${c theme "base00"};
    @define-color window_fg_color ${c theme "base05"};
    @define-color view_bg_color ${c theme "base10"};
    @define-color view_fg_color ${c theme "base05"};
    @define-color headerbar_bg_color ${c theme "base01"};
    @define-color headerbar_fg_color ${c theme "base05"};
    @define-color headerbar_border_color ${c theme "base02"};
    @define-color card_bg_color ${c theme "base01"};
    @define-color card_fg_color ${c theme "base05"};
    @define-color popover_bg_color ${c theme "base01"};
    @define-color popover_fg_color ${c theme "base05"};
    @define-color dialog_bg_color ${c theme "base01"};
    @define-color dialog_fg_color ${c theme "base05"};
    @define-color sidebar_bg_color ${c theme "base10"};
    @define-color sidebar_fg_color ${c theme "base05"};
    @define-color accent_bg_color ${primary};
    @define-color accent_fg_color ${c theme "base00"};
    @define-color accent_color ${primary};
    @define-color destructive_bg_color ${c theme "base08"};
    @define-color destructive_fg_color ${c theme "base00"};
    @define-color success_bg_color ${c theme "base0B"};
    @define-color success_fg_color ${c theme "base00"};
    @define-color warning_bg_color ${c theme "base0A"};
    @define-color warning_fg_color ${c theme "base00"};
    @define-color error_bg_color ${c theme "base08"};
    @define-color error_fg_color ${c theme "base00"};
  '';

  # GNOME keeps stock Adwaita surfaces and receives only the selected palette's
  # accent and semantic colors. Do not override window, card, or header colors.
  gnomeGtkCss = theme:
    let
      primary = theme.primary or (c theme "base0D");
    in ''
    /* StrataOS GNOME accent overrides: ${theme.scheme} (${theme.polarity}) */
    @define-color accent_bg_color ${primary};
    @define-color accent_fg_color ${c theme "base00"};
    @define-color accent_color ${primary};
    @define-color destructive_bg_color ${c theme "base08"};
    @define-color destructive_fg_color ${c theme "base00"};
    @define-color success_bg_color ${c theme "base0B"};
    @define-color success_fg_color ${c theme "base00"};
    @define-color warning_bg_color ${c theme "base0A"};
    @define-color warning_fg_color ${c theme "base00"};
    @define-color error_bg_color ${c theme "base08"};
    @define-color error_fg_color ${c theme "base00"};
  '';

  kittyConf = theme:
    let
      primary = theme.primary or (c theme "base0D");
    in ''
    # StrataOS Terminal Palette: ${theme.scheme}
    background ${c theme "base00"}
    foreground ${c theme "base05"}
    cursor ${primary}
    cursor_text_color ${c theme "base00"}
    selection_background ${c theme "base02"}
    selection_foreground ${c theme "base06"}
    active_border_color ${primary}
    inactive_border_color ${c theme "base01"}
    bell_border_color ${primary}
    url_color ${primary}
    active_tab_background ${primary}
    active_tab_foreground ${c theme "base00"}
    inactive_tab_background ${c theme "base01"}
    inactive_tab_foreground ${c theme "base04"}
    color0 ${c theme "base00"}
    color8 ${c theme "base03"}
    color1 ${c theme "base08"}
    color9 ${c theme "base12"}
    color2 ${c theme "base0B"}
    color10 ${c theme "base14"}
    color3 ${c theme "base0A"}
    color11 ${c theme "base13"}
    color4 ${c theme "base0D"}
    color12 ${c theme "base16"}
    color5 ${c theme "base0E"}
    color13 ${c theme "base17"}
    color6 ${c theme "base0C"}
    color14 ${c theme "base15"}
    color7 ${c theme "base05"}
    color15 ${c theme "base07"}
  '';

  btopTheme = theme: ''
    # StrataOS btop++ Theme: ${theme.scheme}
    theme[main_bg]="${c theme "base00"}"
    theme[main_fg]="${c theme "base05"}"
    theme[title]="${c theme "base06"}"
    theme[hi_fg]="${c theme "base0D"}"
    theme[selected_bg]="${c theme "base02"}"
    theme[selected_fg]="${c theme "base06"}"
    theme[inactive_fg]="${c theme "base03"}"
    theme[proc_misc]="${c theme "base0C"}"
    theme[cpu_box]="${c theme "base0D"}"
    theme[mem_box]="${c theme "base0B"}"
    theme[net_box]="${c theme "base0E"}"
    theme[proc_box]="${c theme "base09"}"
    theme[div_line]="${c theme "base02"}"
    theme[temp_start]="${c theme "base0B"}"
    theme[temp_mid]="${c theme "base0A"}"
    theme[temp_end]="${c theme "base08"}"
    theme[cpu_start]="${c theme "base0C"}"
    theme[cpu_mid]="${c theme "base0D"}"
    theme[cpu_end]="${c theme "base0E"}"
    theme[free_start]="${c theme "base0B"}"
    theme[free_mid]="${c theme "base0C"}"
    theme[free_end]="${c theme "base0D"}"
    theme[cached_start]="${c theme "base0D"}"
    theme[cached_mid]="${c theme "base0E"}"
    theme[cached_end]="${c theme "base08"}"
    theme[available_start]="${c theme "base0B"}"
    theme[available_mid]="${c theme "base0A"}"
    theme[available_end]="${c theme "base08"}"
    theme[used_start]="${c theme "base0B"}"
    theme[used_mid]="${c theme "base0A"}"
    theme[used_end]="${c theme "base08"}"
    theme[download_start]="${c theme "base0B"}"
    theme[download_mid]="${c theme "base0C"}"
    theme[download_end]="${c theme "base0D"}"
    theme[upload_start]="${c theme "base0A"}"
    theme[upload_mid]="${c theme "base09"}"
    theme[upload_end]="${c theme "base08"}"
    theme[process_start]="${c theme "base0B"}"
    theme[process_mid]="${c theme "base0A"}"
    theme[process_end]="${c theme "base08"}"
  '';

  nvimTheme = name: theme: ''
    -- StrataOS Neovim Colorscheme: ${theme.scheme}
    vim.o.background = "${theme.polarity}"
    vim.cmd("highlight clear")
    vim.g.colors_name = "strata-${name}"
    local hi = function(group, opts) vim.api.nvim_set_hl(0, group, opts) end
    hi("Normal",       { fg = "${c theme "base05"}", bg = "${c theme "base00"}" })
    hi("NormalFloat",  { fg = "${c theme "base05"}", bg = "${c theme "base01"}" })
    hi("Comment",      { fg = "${c theme "base03"}", italic = true })
    hi("Constant",     { fg = "${c theme "base09"}" })
    hi("String",       { fg = "${c theme "base0B"}" })
    hi("Identifier",   { fg = "${c theme "base08"}" })
    hi("Function",     { fg = "${c theme "base0D"}" })
    hi("Statement",    { fg = "${c theme "base0E"}" })
    hi("Type",         { fg = "${c theme "base0A"}" })
    hi("Special",      { fg = "${c theme "base0C"}" })
    hi("Visual",       { bg = "${c theme "base02"}" })
    hi("CursorLine",   { bg = "${c theme "base01"}" })
    hi("LineNr",       { fg = "${c theme "base03"}" })
    hi("CursorLineNr", { fg = "${c theme "base0D"}", bold = true })
    hi("StatusLine",   { fg = "${c theme "base05"}", bg = "${c theme "base01"}" })
    hi("DiagnosticError", { fg = "${c theme "base08"}" })
    hi("DiagnosticWarn",  { fg = "${c theme "base0A"}" })
    hi("DiagnosticInfo",  { fg = "${c theme "base0C"}" })
    hi("DiagnosticHint",  { fg = "${c theme "base0B"}" })
  '';

  svgWallpaper = name: theme:
    if lib.hasPrefix "origin-" name then ''
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 3840 2160" width="3840" height="2160">
      <defs>
        <linearGradient id="origin-bg" x1="0%" y1="0%" x2="0%" y2="100%">
          <stop offset="0%" stop-color="${c theme "base10"}"/>
          <stop offset="52%" stop-color="${c theme "base00"}"/>
          <stop offset="100%" stop-color="${c theme "base01"}"/>
        </linearGradient>
        <linearGradient id="origin-band" x1="0%" y1="0%" x2="100%" y2="0%">
          <stop offset="0%" stop-color="${theme.primary or (c theme "base0D")}" stop-opacity="0.14"/>
          <stop offset="50%" stop-color="${theme.primary or (c theme "base0D")}" stop-opacity="0.06"/>
          <stop offset="100%" stop-color="${c theme "base02"}" stop-opacity="0.0"/>
        </linearGradient>
      </defs>
      <rect width="3840" height="2160" fill="url(#origin-bg)"/>
      <rect x="0" y="1420" width="3840" height="2" fill="${theme.primary or (c theme "base0D")}" fill-opacity="0.22"/>
      <rect x="0" y="1422" width="3840" height="238" fill="url(#origin-band)"/>
      <rect x="0" y="1660" width="3840" height="2" fill="${c theme "base02"}" fill-opacity="0.55"/>
      <rect x="0" y="1662" width="3840" height="228" fill="${c theme "base01"}" fill-opacity="0.72"/>
      <rect x="0" y="1890" width="3840" height="2" fill="${c theme "base02"}" fill-opacity="0.75"/>
      <rect x="0" y="1892" width="3840" height="268" fill="${c theme "base02"}" fill-opacity="0.38"/>
    </svg>
    '' else
    let
      accent = theme.primary;
      # Alternating silhouettes keep the upper desktop clear for windows.
      dunes = builtins.elem name [ "apricot-clay" "solar-parchment" "ember-rose" "titanium-amber" ];
      peaks = builtins.elem name [ "sage-paper" "evergreen-mist" "nordic-aurora" ];
      ridge = if dunes then "M0 1480 C1200 2000 2150 620 3840 1160"
        else if peaks then "M0 1490 L840 1070 1620 1430 2730 790 3840 1300"
        else "M0 1320 C1360 610 2140 2150 3840 930";
      sunX = if peaks then "2530" else if dunes then "2860" else "1060";
    in ''
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 3840 2160" width="3840" height="2160">
      <defs>
        <linearGradient id="sky" x2="0%" y2="100%">
          <stop stop-color="${theme.base11}"/>
          <stop offset="0.62" stop-color="${theme.base00}"/>
          <stop offset="1" stop-color="${theme.base02}"/>
        </linearGradient>
        <radialGradient id="glow">
          <stop stop-color="${accent}" stop-opacity="0.32"/>
          <stop offset="1" stop-color="${accent}" stop-opacity="0"/>
        </radialGradient>
        <linearGradient id="slope" x2="75%" y2="65%">
          <stop stop-color="${accent}" stop-opacity="0.52"/>
          <stop offset="1" stop-color="${theme.base01}"/>
        </linearGradient>
        <linearGradient id="sun" x2="0%" y2="100%">
          <stop stop-color="${if dunes then theme.base09 else theme.base0C}"/>
          <stop offset="1" stop-color="${accent}" stop-opacity="0.25"/>
        </linearGradient>
      </defs>
      <rect width="3840" height="2160" fill="url(#sky)"/>
      <circle cx="${sunX}" cy="870" r="1430" fill="url(#glow)"/>
      <circle cx="${sunX}" cy="870" r="260" fill="url(#sun)" opacity="0.8"/>
      <path d="${ridge} V2160 H0 Z" fill="url(#slope)"/>
      <path d="${ridge}" fill="none" stroke="${accent}" stroke-opacity="0.55" stroke-width="3"/>
      <path d="M0 1660 Q900 1070 2020 1510 T3840 1320 V2160 H0 Z" fill="${theme.base02}" opacity="0.85"/>
      <path d="M0 1500 Q980 2060 2270 1580 T3840 1520 V2160 H0 Z" fill="url(#slope)"/>
      <path d="M0 1740 Q820 1530 1930 1840 T3840 1690 V2160 H0 Z" fill="${theme.base10}" opacity="0.88"/>
    </svg>
  '';

  enrichedThemes = lib.mapAttrs (name: theme: theme // {
    id = name;
    mode = theme.polarity;
  }) themes;

  byTheme = lib.mapAttrs (name: theme: {
    kdeColors = kdeColorScheme theme;
    gtkCss = gtkCss theme;
    gnomeGtkCss = gnomeGtkCss theme;
    kittyConf = kittyConf theme;
    btopTheme = btopTheme theme;
    nvimLua = nvimTheme name theme;
    wallpaperSvg = svgWallpaper name theme;
  }) enrichedThemes;

  contract = import ../contract.nix;

  themesList = map (id:
    let theme = enrichedThemes.${id}; in {
      inherit id;
      inherit (theme) name scheme slug mode polarity family contrast description primary;
      bg0 = theme.base00;
      fg0 = theme.base05;
      surface = theme.base01;
      surface_alt = theme.base02;
      muted = theme.base03;
      inherit (theme) base00 base05 base0D base0C;
      swatches = [ theme.base08 theme.base09 theme.base0A theme.base0B theme.base0C theme.base0D theme.base0E ];
    }
  ) contract.palettes;

  themesMetadata = builtins.toJSON themesList;

  mkThemesPack = pkgs:
    let
      themeCommands = lib.concatStringsSep "\n" (lib.mapAttrsToList (id: t: ''
        mkdir -p "$out/share/strata/themes/${id}"
        cp ${pkgs.writeText "${id}.colors" t.kdeColors} "$out/share/color-schemes/${id}.colors"
        cp ${pkgs.writeText "${id}.colors" t.kdeColors} "$out/share/strata/themes/${id}/kde.colors"
        cp ${pkgs.writeText "${id}-gtk.css" t.gtkCss} "$out/share/strata/themes/${id}/gtk.css"
        cp ${pkgs.writeText "${id}-gnome-gtk.css" t.gnomeGtkCss} "$out/share/strata/themes/${id}/gnome-gtk.css"
        cp ${pkgs.writeText "${id}-kitty.conf" t.kittyConf} "$out/share/strata/themes/${id}/kitty.conf"
        cp ${pkgs.writeText "${id}-btop.theme" t.btopTheme} "$out/share/strata/themes/${id}/btop.theme"
        cp ${pkgs.writeText "${id}-nvim.lua" t.nvimLua} "$out/share/strata/themes/${id}/nvim.lua"
        cp ${pkgs.writeText "${id}-wallpaper.svg" t.wallpaperSvg} "$out/share/strata/themes/${id}/wallpaper.svg"
        cp ${pkgs.writeText "${id}-wallpaper.svg" t.wallpaperSvg} "$out/share/wallpapers/StrataOS/contents/images/${id}.svg"
      '') byTheme);
    in
    pkgs.runCommandLocal "strata-themes-pack-2.0.0" { } ''
      mkdir -p "$out/share/color-schemes"
      mkdir -p "$out/share/strata/themes"
      mkdir -p "$out/share/wallpapers/StrataOS/contents/images"
      cp ${pkgs.writeText "themes.json" themesMetadata} "$out/share/strata/themes/themes.json"
      ${themeCommands}
    '';
in
{
  inherit byTheme mkThemesPack;
  themes = enrichedThemes;
  themesJson = themesMetadata;
}
