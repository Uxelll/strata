# StrataOS Desktop Experience: KDE Plasma 6 Wayland, PipeWire Pro-Audio, Curated Applications,
# Declarative Multi-Monitor Topology, and Capability-Checked VRR.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;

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
  config = lib.mkIf cfg.desktop.enable {
    # ── Upstream KDE GTK Config Segfault Mitigation Overlay ─────────────────
    nixpkgs.overlays = [
      (_final: prev: {
        kdePackages = prev.kdePackages.overrideScope (_kfinal: kprev: {
          kde-gtk-config = kprev.kde-gtk-config.overrideAttrs (old: {
            postInstall = (old.postInstall or "") + ''
              rm -f "$out/lib/kconf_update_bin/gtk_theme"
              rm -f "$out/share/kconf_update/gtkconfig.upd"
            '';
          });
        });
      })
    ];

    # ── KDE Plasma 6 Wayland Compositor & Display Manager ───────────────────
    services.desktopManager.plasma6.enable = true;
    services.displayManager.plasma-login-manager.enable = true;

    environment.plasma6.excludePackages = with pkgs.kdePackages; [
      plasma-browser-integration
      konsole
      oxygen
      elisa
      gwenview
      okular
      kate
      khelpcenter
      baloo-widgets
      krdp
    ];

    # Prevent background file indexing spikes on desktop/laptop storage.
    environment.etc."xdg/baloofilerc".text = ''
      [Basic Settings]
      Indexing-Enabled=false
    '';

    # ── PipeWire Low-Latency Audio & Multimedia ─────────────────────────────
    services.pulseaudio.enable = false;
    services.pipewire = {
      enable = true;
      alsa.enable = true;
      alsa.support32Bit = true;
      pulse.enable = true;
      jack.enable = true;
      wireplumber.enable = true;
    };

    # ── Wayland Native Session Environment ──────────────────────────────────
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
        inter
        noto-fonts
        noto-fonts-cjk-sans
        noto-fonts-color-emoji
        nerd-fonts.jetbrains-mono
      ];
      fontconfig = {
        enable = true;
        defaultFonts = {
          sansSerif = [ "Inter" "Noto Sans" ];
          serif = [ "Noto Serif" ];
          monospace = [ "JetBrainsMono Nerd Font" ];
          emoji = [ "Noto Color Emoji" ];
        };
      };
    };

    # ── XDG Desktop Portals & Sandboxed App Support ─────────────────────────
    xdg.portal = {
      enable = true;
      extraPortals = [
        pkgs.kdePackages.xdg-desktop-portal-kde
        pkgs.xdg-desktop-portal-gtk
      ];
    };

    services.flatpak.enable = cfg.features.flatpak;

    # ── Curated Everyday Desktop Suite ──────────────────────────────────────
    environment.systemPackages = with pkgs; [
      kitty
      mpv
      imv
      brave-origin
      fzf
      wl-clipboard
      playerctl
      kdePackages.dolphin
      kdePackages.ark
      kdePackages.spectacle
    ];

    # ── Declarative Monitor Topology & Capability-Checked VRR Service ───────
    systemd.user.services.strata-display-apply = {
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
            /vrr:/ && out != "" { print out; out = "" }
          ' | while read -r vrr_out; do
            [ -n "$vrr_out" ] && "$KSD" "output.$vrr_out.vrrpolicy.automatic" 2>/dev/null || true
          done
        ''}
      '';
    };
  };
}
