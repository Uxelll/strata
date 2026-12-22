# Desktop Experience, Declarative Multi-Monitor Topology, and Shader Cache Quota Check.
{ lib, strataLib, pkgs }:

let
  deskCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "desktop";
      extraPackages = [ "firefox" "firefox" ];
      storage.disk = "/dev/vda";
      theme.palette = "alabaster-ink";
      desktop = {
        enable = true;
        profile = "reduced-motion";
        audioProfile = "low-latency";
        kdeConnect = true;
        nightLight = {
          enable = true;
          temperature = 3700;
        };
        monitors = [
          {
            output = "DP-1";
            mode = "2560x1440@165";
            position = "0,0";
            scale = "1.25";
            vrr = "automatic";
            rotation = "normal";
          }
        ];
      };
      hardware = {
        thunderbolt = true;
        batteryChargeLimit = 80;
      };
      features = {
        virtualization = true;
        waydroid = true;
        scanning = true;
        nixLd = true;
        projectTools = true;
      };
      performance.shaderCacheMaxGiB = 6;
    };
  }).config;

  gnomeCfg = (strataLib.mkStrataSystem {
    strata = {
      desktop.environment = "gnome";
      storage.disk = "/dev/vda";
    };
  }).config;

  serverCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "server";
      features = {
        projectTools = true;
        waydroid = true;
      };
      storage.disk = "/dev/vda";
    };
  }).config;

  tack = import ../nix/tack-pins.nix { inherit lib; };
  btopPin = tack.validatedPins.btop;
  tackPin = {
    current = { inherit (btopPin) rev narHash; };
  };
  tackServerCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "server";
      storage.disk = "/dev/vda";
      tack = { enabled = true; pins.btop = tackPin; };
    };
  }).config;
  tackDisabledCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "server";
      storage.disk = "/dev/vda";
      tack = { enabled = false; pins.btop = tackPin; };
    };
  }).config;

  displayScript = deskCfg.systemd.user.services.strata-display-apply.script;
  activatedText = deskCfg.environment.etc."strata/activated-manifest.json".text;
  activatedDoc = builtins.fromJSON activatedText;
  assertedTackDoc = builtins.fromJSON tackServerCfg.environment.etc."strata/activated-manifest.json".text;
  pkgNames = cfg: map (p: p.pname or (p.name or "")) cfg.environment.systemPackages;

  # At first login ~/.nix-profile may not exist yet. Both the launcher and
  # its Exec command must resolve from the persistent profile through PAM.
  hasProfilePath = cfg: variable: suffix:
    lib.any (line:
      lib.hasPrefix "${variable} " line
      && lib.hasInfix "@{HOME}/.local/state/nix/profiles/profile/${suffix}" line
    ) (lib.splitString "\n" cfg.environment.etc."pam/environment".text);

  assertions = [
    activatedDoc.features.projectTools
    activatedDoc.features.waydroid
    deskCfg.virtualisation.waydroid.enable
    (builtins.elem "waydroid" (pkgNames deskCfg))
    (builtins.elem "waydroid0" deskCfg.networking.firewall.trustedInterfaces)
    (!gnomeCfg.virtualisation.waydroid.enable)
    (!serverCfg.virtualisation.waydroid.enable)
    (!(builtins.elem "waydroid0" serverCfg.networking.firewall.trustedInterfaces))
    deskCfg.programs.direnv.enable
    (builtins.elem "devenv" (pkgNames deskCfg))
    (builtins.elem "direnv" (pkgNames deskCfg))
    (tackServerCfg.strata.tack.pins.btop.previous == null)
    (builtins.length tackServerCfg.nixpkgs.overlays == 1)
    (builtins.length tackDisabledCfg.nixpkgs.overlays == 0)
    (builtins.length serverCfg.nixpkgs.overlays == 0)
    (tackServerCfg.strata.tack.enabled == true)
    (assertedTackDoc.tack.enabled == true)
    (assertedTackDoc.tack.pins.btop.current.rev == btopPin.rev)
    (activatedDoc.tack.enabled == false)
    (!gnomeCfg.programs.strataSuite.projectTools)
    (!gnomeCfg.programs.direnv.enable)
    (!serverCfg.programs.direnv.enable)
    (!(builtins.elem "devenv" (pkgNames serverCfg)))
    (lib.all (cfg: hasProfilePath cfg "PATH" "bin" && hasProfilePath cfg "XDG_DATA_DIRS" "share") [
      deskCfg
      gnomeCfg
    ])
    (activatedDoc.desktop.environment == "plasma")
    (gnomeCfg.services.desktopManager.gnome.enable)
    (gnomeCfg.services.displayManager.gdm.enable)
    (!gnomeCfg.services.desktopManager.plasma6.enable)
    (!gnomeCfg.services.displayManager.plasma-login-manager.enable)
    (!(gnomeCfg.systemd.user.services ? strata-display-apply))
    (!(gnomeCfg.environment.etc ? "xdg/baloofilerc"))
    ((builtins.fromJSON gnomeCfg.environment.etc."strata/activated-manifest.json".text).desktop.environment == "gnome")
    (!serverCfg.services.desktopManager.gnome.enable)
    # 1. Plasma 6 Wayland + plasma-login-manager enabled on desktop, disabled on server
    (deskCfg.services.desktopManager.plasma6.enable == true)
    (deskCfg.services.displayManager.plasma-login-manager.enable == true)
    (serverCfg.strata.desktop.enable == false)
    (serverCfg.services.desktopManager.plasma6.enable == false)

    # 2. Declarative monitor topology wired into strata-display-apply user service
    (lib.hasInfix "output.DP-1" displayScript)
    (lib.hasInfix "output.DP-1.mode.2560x1440@165" displayScript)
    (lib.hasInfix "output.DP-1.scale.1.25" displayScript)
    (lib.hasInfix "output.DP-1.vrrpolicy.automatic" displayScript)

    # 3. Daylight theme (alabaster-ink) sets gtk-application-prefer-dark-theme=0
    (lib.hasInfix "gtk-application-prefer-dark-theme=0" deskCfg.environment.etc."xdg/gtk-3.0/settings.ini".text)
    (lib.hasInfix "gtk-enable-animations=0" deskCfg.environment.etc."xdg/gtk-3.0/settings.ini".text)

    # 3a. Plasma uses Breeze; GNOME uses Adwaita, which is the only cursor theme
    # installed by the GNOME module. Referring to breeze_cursors under GNOME
    # leaves Mutter without a cursor theme and renders a square placeholder.
    (lib.hasInfix "gtk-cursor-theme-name=breeze_cursors" deskCfg.environment.etc."xdg/gtk-3.0/settings.ini".text)
    (lib.hasInfix "gtk-cursor-theme-name=Adwaita" gnomeCfg.environment.etc."xdg/gtk-3.0/settings.ini".text)
    (lib.hasInfix "gtk-icon-theme-name=Adwaita" gnomeCfg.environment.etc."xdg/gtk-3.0/settings.ini".text)
    (lib.hasInfix "gtk-font-name=Adwaita Sans, 11" gnomeCfg.environment.etc."xdg/gtk-3.0/settings.ini".text)
    (lib.hasInfix "accent_bg_color" gnomeCfg.environment.etc."xdg/gtk-4.0/gtk.css".text)
    (!lib.hasInfix "window_bg_color" gnomeCfg.environment.etc."xdg/gtk-4.0/gtk.css".text)
    (lib.hasInfix "accent_bg_color" gnomeCfg.systemd.user.services.strata-user-seeds.script
      || lib.hasInfix "gnome-gtk.css" gnomeCfg.systemd.user.services.strata-user-seeds.script)
    (lib.any
      (db: (db.settings."org/gnome/desktop/interface".cursor-theme or null) == "Adwaita")
      gnomeCfg.programs.dconf.profiles.user.databases)
    (lib.any
      (db: (db.settings."org/gnome/desktop/interface".font-name or null) == "Adwaita Sans 11")
      gnomeCfg.programs.dconf.profiles.user.databases)
    (lib.any
      (db: (db.settings."org/gnome/desktop/interface".accent-color or null) != null)
      gnomeCfg.programs.dconf.profiles.user.databases)

    # 3b. Kitty ships batteries-included defaults that follow the motion profile.
    (lib.hasInfix "shell_integration enabled" deskCfg.environment.etc."xdg/kitty/kitty.conf".text)
    (lib.hasInfix "tab_bar_style    powerline" deskCfg.environment.etc."xdg/kitty/kitty.conf".text)
    (lib.hasInfix "notify_on_cmd_finish unfocused" deskCfg.environment.etc."xdg/kitty/kitty.conf".text)
    (lib.hasInfix "scrollback_pager_history_size 64" deskCfg.environment.etc."xdg/kitty/kitty.conf".text)
    (lib.hasInfix "cursor_trail     0" deskCfg.environment.etc."xdg/kitty/kitty.conf".text)
    (lib.hasInfix "visual_bell_duration 0.0" deskCfg.environment.etc."xdg/kitty/kitty.conf".text)
    (lib.hasInfix "cursor_trail     300" gnomeCfg.environment.etc."xdg/kitty/kitty.conf".text)
    (lib.hasInfix "visual_bell_duration 0.12" gnomeCfg.environment.etc."xdg/kitty/kitty.conf".text)
    (lib.hasInfix "url_color #" deskCfg.environment.etc."xdg/kitty/current-theme.conf".text)

    # 3c. Zsh ships interactive completion, autosuggestions and syntax highlighting.
    (deskCfg.programs.zsh.enable == true)
    (deskCfg.programs.zsh.enableCompletion == true)
    (deskCfg.programs.zsh.enableBashCompletion == true)
    (deskCfg.programs.zsh.autosuggestions.enable == true)
    (deskCfg.programs.zsh.syntaxHighlighting.enable == true)
    (deskCfg.programs.zsh.histSize == 100000)
    (lib.hasInfix "zsh-autosuggestions" deskCfg.environment.etc."zshrc".text)
    (lib.hasInfix "zsh-syntax-highlighting" deskCfg.environment.etc."zshrc".text)
    (lib.hasInfix "matcher-list" deskCfg.environment.etc."zshrc".text)

    # 4. PipeWire pro-audio, BT codecs, KDE Connect, virtualization, scanning, nix-ld & shader cache pruner
    (deskCfg.services.pipewire.enable == true)
    (deskCfg.services.pulseaudio.enable == false)
    (deskCfg.services.pipewire.jack.enable == false)
    (deskCfg.services.pipewire.extraConfig.pipewire ? "92-strata-low-latency")
    (deskCfg.services.pipewire.wireplumber.extraConfig ? "51-strata-bluetooth-codecs")
    (deskCfg.programs.kdeconnect.enable == true)
    (deskCfg.services.colord.enable == true)
    (deskCfg.services.hardware.bolt.enable == true)
    (deskCfg.systemd.services ? strata-battery-charge-limit)
    (deskCfg.virtualisation.libvirtd.enable == true)
    (deskCfg.programs.virt-manager.enable == true)
    (deskCfg.programs.nix-ld.enable == true)
    (deskCfg.hardware.sane.enable == true)
    (builtins.elem "libvirtd" deskCfg.users.users.user.extraGroups)
    (builtins.elem "scanner" deskCfg.users.users.user.extraGroups)
    (builtins.elem pkgs.firefox deskCfg.environment.systemPackages)
    (builtins.elem pkgs.pipewire.jack deskCfg.environment.systemPackages)
    (deskCfg.environment.sessionVariables.MESA_SHADER_CACHE_MAX_SIZE == "6G")
    (deskCfg.systemd.services ? strata-shader-cache-prune)
    (!(deskCfg.systemd.timers ? strata-shader-cache-prune))
    (!deskCfg.nix.gc.automatic)

    ((builtins.fromJSON deskCfg.environment.etc."strata/builtins.json".text)."kdePackages.dolphin" == "Plasma")
    (!((builtins.fromJSON gnomeCfg.environment.etc."strata/builtins.json".text) ? "kdePackages.dolphin"))
    (!((builtins.fromJSON serverCfg.environment.etc."strata/builtins.json".text) ? firefox))
    (builtins.length (builtins.filter (name: name == "firefox") (pkgNames deskCfg)) == 1)
    # 4a. Multi-source software support & GNOME debloat contracts
    (deskCfg.programs.appimage.enable == true)
    (deskCfg.programs.appimage.binfmt == true)
    (!serverCfg.programs.appimage.enable)
    (deskCfg.systemd.services ? strata-flatpak-flathub)
    (lib.hasInfix "remote-add --system" deskCfg.systemd.services.strata-flatpak-flathub.script)
    (gnomeCfg.services.gnome.games.enable == false)
    (gnomeCfg.services.gnome.localsearch.enable == false)
    (gnomeCfg.services.gnome.tinysparql.enable == false)
    (gnomeCfg.services.gnome.gnome-remote-desktop.enable == false)
    (gnomeCfg.services.gnome.gnome-software.enable == false)
    (gnomeCfg.services.gnome.rygel.enable == false)
    (gnomeCfg.services.gnome.gnome-user-share.enable == false)
    (gnomeCfg.services.gnome.gnome-initial-setup.enable == false)
    (gnomeCfg.services.gnome.gnome-browser-connector.enable == false)
    (lib.intersectLists [
      "gnome-tour" "gnome-user-docs" "yelp" "epiphany" "gnome-console"
      "gnome-maps" "gnome-weather" "gnome-contacts" "gnome-calendar"
      "gnome-clocks" "gnome-music" "gnome-characters" "gnome-connections"
      "gnome-font-viewer" "gnome-logs" "decibels" "showtime" "snapshot"
    ] (pkgNames gnomeCfg) == [ ])

    # 5. Activated generation manifest snapshot exported without internal/derived fields
    (activatedText != null)
    (activatedDoc.theme.palette == "alabaster-ink")
    (activatedDoc.desktop.profile == "reduced-motion")
    (activatedDoc.desktop.audioProfile == "low-latency")
    (activatedDoc.desktop.nightLight.enable == true)
    (activatedDoc.desktop.nightLight.temperature == 3700)
    (activatedDoc.recovery.retention == 14)
    (activatedDoc.performance.shaderCacheMaxGiB == 6)
    (!(activatedDoc ? stateless))
    (!(activatedDoc.desktop ? enable))
    (!(activatedDoc.storage ? luksKeyFile))

    # 6. Headless servers receive zero-GUI strata-priv-helper without strata-desktop or GUI shell aliases
    (builtins.elem "strata-priv-helper" (pkgNames deskCfg))
    (builtins.elem "strata-desktop" (pkgNames deskCfg))
    (deskCfg.environment.shellAliases ? strata-app)
    (builtins.elem "strata-priv-helper" (pkgNames serverCfg))
    (!(builtins.elem "strata-desktop" (pkgNames serverCfg)))
    (!(serverCfg.environment.shellAliases ? strata-app))
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-desktop" { nativeBuildInputs = [ pkgs.jq ]; } ''
  export HOME="$TMPDIR/gnome"
  mkdir -p "$HOME/.config/"{gtk-3.0,gtk-4.0}
  gtk3="$HOME/.config/gtk-3.0/settings.ini"
  gtk4="$HOME/.config/gtk-4.0/settings.ini"
  cat > legacy <<'EOF'
  [Settings]
  gtk-application-prefer-dark-theme=1
  gtk-theme-name=Breeze-Dark
  gtk-icon-theme-name=breeze-dark
  gtk-cursor-theme-name=breeze_cursors
  gtk-cursor-theme-size=24
  gtk-font-name=Inter, 10
  gtk-enable-animations=1
  EOF
  cp legacy "$gtk3"
  ln -s "$PWD/legacy" "$gtk4"
  themes=${(import ../modules/design/assets.nix { inherit lib; }).mkThemesPack pkgs}/share/strata/themes
  css3="$HOME/.config/gtk-3.0/gtk.css"
  css4="$HOME/.config/gtk-4.0/gtk.css"
  cp "$themes/alabaster-ink/gtk.css" "$css3"
  echo '/* custom */' > "$css4"
  sed 's|/etc/xdg/[^"]*|/dev/null|g' \
    ${pkgs.writeText "gnome-seeds.sh" gnomeCfg.systemd.user.services.strata-user-seeds.script} > seeds.sh
  bash seeds.sh
  grep -qx 'gtk-cursor-theme-name=Adwaita' "$gtk3"
  test -L "$gtk4"
  cmp "$themes/alabaster-ink/gnome-gtk.css" "$css3"
  grep -q custom "$css4"
  rm "$gtk4"
  cp legacy custom
  echo 'gtk-font-name=Custom 12' >> custom
  cp custom "$gtk4"
  rm "$HOME/.config/strata/gtk-adwaita-v1"
  inode=$(stat -c %i "$gtk3")
  bash seeds.sh
  cmp custom "$gtk4"
  test "$(stat -c %i "$gtk3")" = "$inode"
  cp legacy "$gtk3"
  bash seeds.sh
  cmp legacy "$gtk3"

  kwin_seed="$(printf '%s\n' ${lib.escapeShellArg deskCfg.systemd.user.services.strata-user-seeds.script} | grep -oE '/nix/store/[0-9a-z]+-kwinrc-seed' | head -n 1)"
  test -n "$kwin_seed"
  grep -q 'NightTemperature=3700' "$kwin_seed"

  # A successful wallpaper command can precede desktop creation at login.
  export HOME="$TMPDIR/home"
  mkdir -p "$HOME/.config/strata"
  echo origin-stone > "$HOME/.config/strata/current-theme"
  plasma-apply-colorscheme() { :; }
  plasma-apply-desktoptheme() { :; }
  plasma-apply-wallpaperimage() { echo "$1" >> attempts; }
  sleep() { :; }
  busctl() {
    case "$(wc -l < attempts)" in
      1) echo '{"data":[{}]}' ;;
      2) echo '{"data":[{"Image":{"data":"file:///old.svg"}}]}' ;;
      *) jq -n --arg url "file://$(tail -1 attempts)" '{data:[{Image:{data:$url}}]}' ;;
    esac
  }
  sync_script=${pkgs.writeText "theme-sync.sh" deskCfg.systemd.user.services.strata-plasma-theme-sync.script}
  (source "$sync_script")
  test "$(wc -l < attempts)" = 3
  grep -q '/origin-stone/wallpaper.svg$' attempts
  busctl() { echo '{"data":[{}]}'; }
  if (source "$sync_script"); then exit 1; fi
  echo "PASS: Desktop experience, audio profiles, Night Light, features, and shader cache quota verified." > "$out"
''
