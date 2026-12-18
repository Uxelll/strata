# Desktop Experience, Declarative Multi-Monitor Topology, and Shader Cache Quota Check.
{ lib, strataLib, pkgs }:

let
  deskCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "desktop";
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
        scanning = true;
        nixLd = true;
      };
      performance.shaderCacheMaxGiB = 6;
    };
  }).config;

  serverCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "server";
      storage.disk = "/dev/vda";
    };
  }).config;

  displayScript = deskCfg.systemd.user.services.strata-display-apply.script;
  activatedText = deskCfg.environment.etc."strata/activated-manifest.json".text;
  activatedDoc = builtins.fromJSON activatedText;
  pkgNames = cfg: map (p: p.pname or (p.name or "")) cfg.environment.systemPackages;

  assertions = [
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
pkgs.runCommandLocal "check-strata-desktop" { } ''
  kwin_seed="$(printf '%s\n' ${lib.escapeShellArg deskCfg.systemd.user.services.strata-user-seeds.script} | grep -oE '/nix/store/[0-9a-z]+-kwinrc-seed' | head -n 1)"
  test -n "$kwin_seed"
  grep -q 'NightTemperature=3700' "$kwin_seed"
  echo "PASS: Desktop experience, audio profiles, Night Light, features, and shader cache quota verified." > "$out"
''
