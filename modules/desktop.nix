# StrataOS Desktop Experience: KDE Plasma 6 or GNOME, PipeWire Pro-Audio, Curated Applications,
# Declarative Multi-Monitor Topology, and Capability-Checked VRR.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;
  perUserFlatpak = cfg.persistence.preset == "minimal";
  plasma = cfg.desktop.environment == "plasma";

  monitorCmds = lib.concatMapStringsSep "\n" (m:
    let
      out = lib.escapeShellArg "output.${m.output}";
      modeArg = lib.optionalString (m.mode != "preferred" && m.mode != "")
        (lib.escapeShellArg "output.${m.output}.mode.${m.mode}");
      posArg = lib.optionalString (m.position != "auto" && m.position != "")
        (lib.escapeShellArg "output.${m.output}.position.${m.position}");
      scaleArg = lib.escapeShellArg "output.${m.output}.scale.${m.scale}";
      rotArg = lib.escapeShellArg "output.${m.output}.rotation.${m.rotation}";
      vrrArg = lib.escapeShellArg "output.${m.output}.vrrpolicy.${m.vrr}";
    in ''
      "$KSD" ${out}.enable ${modeArg} ${posArg} ${scaleArg} ${rotArg} ${vrrArg} 2>/dev/null || true
    ''
  ) cfg.desktop.monitors;
in
{
  options.programs.strataSuite = {
    extras = lib.mkOption {
      type = lib.types.bool;
      default = cfg.edition != "origin";
      description = "Install media players, image viewer and desktop utility extras.";
    };
    projectTools = lib.mkOption {
      type = lib.types.bool;
      default = cfg.features.projectTools;
      description = "Enable devenv and direnv for project-local development shells.";
    };
    appImages = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Register AppImage execution support.";
    };
  };
  config = lib.mkIf cfg.desktop.enable {
    # ── Upstream KDE GTK Config Segfault Mitigation Overlay ─────────────────
    # Post-processes the binary-cached package without recompiling C++/Qt6/KF6 from source.
    # Audited on nixpkgs Plasma 6.8.2: keep until verified on a live Plasma 6 Wayland session
    # that `kconf_update_bin/gtk_theme` no longer crashes on clean stateless home directories.
    nixpkgs.overlays = lib.optionals plasma [
      (final: prev: {
        kdePackages = prev.kdePackages.overrideScope (_kfinal: kprev: {
          kde-gtk-config = final.runCommandLocal "kde-gtk-config-${kprev.kde-gtk-config.version}" {
            inherit (kprev.kde-gtk-config) pname version meta;
            passthru = kprev.kde-gtk-config.passthru or { };
          } ''
            mkdir -p "$out"
            cp -a ${kprev.kde-gtk-config}/. "$out/"
            chmod -R u+w "$out"
            rm -f "$out/lib/kconf_update_bin/gtk_theme"
            rm -f "$out/share/kconf_update/gtkconfig.upd"
          '';
        });
      })
    ];

    # ── KDE Plasma 6 Wayland Compositor & Display Manager ───────────────────
    services.desktopManager.plasma6.enable = plasma;
    services.displayManager.plasma-login-manager.enable = plasma;
    services.desktopManager.gnome.enable = !plasma;
    services.displayManager.gdm.enable = !plasma;

    # Ensure /run/opengl-driver and /run/plasmalogin tmpfiles are materialized before greeter starts.
    systemd.services.plasmalogin = lib.mkIf plasma {
      after = [ "systemd-tmpfiles-setup.service" ];
      requires = [ "systemd-tmpfiles-setup.service" ];
    };

    programs.kde-pim.enable = lib.mkIf (plasma && cfg.edition == "origin") false;
    services.speechd.enable = lib.mkIf (cfg.edition == "origin") (lib.mkForce false);
    environment.plasma6.excludePackages = with pkgs.kdePackages; lib.optionals plasma ([
      plasma-browser-integration
      plasma-workspace-wallpapers
      konsole
      oxygen
      elisa
      gwenview
      okular
      kate
      khelpcenter
      baloo-widgets
      krdp
    ] ++ lib.optionals (cfg.edition == "origin") [
      discover
      qrca
    ]);

    # Prevent background file indexing spikes on desktop/laptop storage.
    environment.etc."xdg/baloofilerc" = lib.mkIf plasma { text = ''
      [Basic Settings]
      Indexing-Enabled=false
    ''; };

    # ── GNOME Debloat (Mirror Plasma Exclusions & Disable Unused Daemons) ───
    services.gnome = lib.mkIf (!plasma) {
      games.enable = false;
      gnome-initial-setup.enable = false;
      localsearch.enable = false;
      tinysparql.enable = false;
      rygel.enable = false;
      gnome-user-share.enable = false;
      gnome-remote-desktop.enable = false;
      gnome-software.enable = false;
      gnome-browser-connector.enable = false;
      evolution-data-server.enable = lib.mkIf (cfg.edition == "origin") (lib.mkForce false);
    };

    environment.gnome.excludePackages = with pkgs; lib.optionals (!plasma) ([
      gnome-tour
      gnome-user-docs
      yelp
      epiphany
      gnome-console
      gnome-maps
      gnome-weather
      gnome-contacts
      gnome-calendar
      gnome-clocks
      gnome-music
      gnome-characters
      gnome-connections
      gnome-font-viewer
      gnome-logs
      gnome-backgrounds
      decibels
      showtime
      snapshot
    ] ++ lib.optional (!cfg.features.scanning) simple-scan);

    # ── PipeWire Low-Latency Audio & Multimedia ─────────────────────────────
    services.pulseaudio.enable = false;
    services.pipewire = {
      enable = true;
      alsa.enable = true;
      alsa.support32Bit = true;
      pulse.enable = true;
      # JACK compatibility is provided via pw-jack wrapper to avoid deprecated global LD_LIBRARY_PATH
      jack.enable = false;
      wireplumber = {
        enable = true;
        extraConfig = lib.mkIf cfg.features.bluetooth {
          "51-strata-bluetooth-codecs" = {
            "monitor.bluez.properties" = {
              "bluez5.enable-sbc-xq" = true;
              "bluez5.enable-msbc" = true;
              "bluez5.enable-hw-volume" = true;
              "bluez5.codecs" = [ "ldac" "aptx_hd" "aptx" "aac" "sbc_xq" "sbc" ];
            };
          };
        };
      };
      extraConfig.pipewire = lib.mkIf (cfg.desktop.audioProfile == "low-latency") {
        "92-strata-low-latency" = {
          "context.properties" = {
            "default.clock.rate" = 48000;
            "default.clock.allowed-rates" = [ 44100 48000 88200 96000 ];
            "default.clock.quantum" = 256;
            "default.clock.min-quantum" = 64;
            "default.clock.max-quantum" = 1024;
          };
        };
      };
    };

    programs.kdeconnect = lib.mkIf cfg.desktop.kdeConnect {
      enable = true;
    };

    # ── Wayland Native Session Environment ──────────────────────────────────
    # A stateless home loses ~/.nix-profile until Nix runs again. Include the
    # persistent profile directly so the first desktop index sees share/ and bin/.
    environment.profiles = [ "$HOME/.local/state/nix/profiles/profile" ];

    environment.sessionVariables = {
      NIXOS_OZONE_WL = "1";
      QT_QPA_PLATFORM = "wayland;xcb";
      SDL_VIDEODRIVER = "wayland";
      MOZ_ENABLE_WAYLAND = "1";
    };

    # ── Typography & Fontconfig Hierarchy ───────────────────────────────────
    fonts = {
      enableDefaultPackages = false;
      packages = with pkgs; [
        adwaita-fonts
        inter
        noto-fonts
        noto-fonts-cjk-sans
        noto-fonts-color-emoji
        nerd-fonts.jetbrains-mono
      ];
      fontconfig = {
        enable = true;
        defaultFonts = {
          sansSerif = [ "Adwaita Sans" "Inter" "Noto Sans" ];
          serif = [ "Noto Serif" ];
          monospace = [ "Adwaita Mono" "JetBrainsMono Nerd Font" ];
          emoji = [ "Noto Color Emoji" ];
        };
      };
    };

    # ── XDG Desktop Portals & Sandboxed App Support ─────────────────────────
    xdg.portal = {
      enable = true;
      extraPortals = [ pkgs.xdg-desktop-portal-gtk ]
        ++ lib.optional plasma pkgs.kdePackages.xdg-desktop-portal-kde;
    };

    services.flatpak.enable = cfg.features.flatpak;
    virtualisation.waydroid.enable = cfg.features.waydroid;

    # The desktop retries registration in the same scope on demand.
    systemd.services.strata-flatpak-flathub = lib.mkIf cfg.features.flatpak {
      description = "Ensure Flathub remote is registered for Flatpak";
      environment.HOME = lib.mkIf perUserFlatpak config.users.users.${cfg.username}.home;
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        Type = "oneshot";
        User = lib.mkIf perUserFlatpak cfg.username;
        TimeoutStartSec = "30s";
        RemainAfterExit = true;
      };
      script = ''
        ${pkgs.flatpak}/bin/flatpak remote-add ${if perUserFlatpak then "--user" else "--system"} --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
      '';
    };

    programs.direnv.enable = lib.mkIf config.programs.strataSuite.projectTools true;
    programs.appimage = lib.mkIf config.programs.strataSuite.appImages {
      enable = true;
      binfmt = true;
    };

    # ── Declarative Monitor Topology & Capability-Checked VRR Service ───────
    systemd.user.services.strata-display-apply = lib.mkIf plasma {
      description = "StrataOS Declarative Monitor Layout & Capability-Checked VRR Engine";
      wantedBy = [ "plasma-workspace.target" "graphical-session.target" ];
      after = [ "plasma-kwin_wayland.service" "graphical-session.target" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
      };
      script = ''
        KSD="${pkgs.kdePackages.libkscreen}/bin/kscreen-doctor"
        [ -x "$KSD" ] || exit 0

        # 1. Apply explicit declarative monitor topology from strata.desktop.monitors
        ${monitorCmds}

        # 2. Apply capability-checked automatic VRR on outputs supporting VRR
        ${lib.optionalString (cfg.desktop.monitors == [ ]) ''
          "$KSD" -o 2>/dev/null | ${pkgs.gnused}/bin/sed 's/\x1b\[[0-9;]*m//g' | ${pkgs.gawk}/bin/awk '
            /^Output:/ { out = $3 }
            /^[ \t]*[Vv]rr:/ && out != "" { print out; out = "" }
          ' | while read -r vrr_out; do
            [ -n "$vrr_out" ] && "$KSD" "output.$vrr_out.vrrpolicy.automatic" 2>/dev/null || true
          done
        ''}
      '';
    };
  };
}
