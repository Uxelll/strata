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

    # 4. PipeWire pro-audio & shader cache pruner (pw-jack without deprecated global LD_LIBRARY_PATH)
    (deskCfg.services.pipewire.enable == true)
    (deskCfg.services.pulseaudio.enable == false)
    (deskCfg.services.pipewire.jack.enable == false)
    (builtins.elem pkgs.firefox deskCfg.environment.systemPackages)
    (builtins.elem pkgs.pipewire.jack deskCfg.environment.systemPackages)
    (deskCfg.environment.sessionVariables.MESA_SHADER_CACHE_MAX_SIZE == "6G")
    (deskCfg.systemd.services ? strata-shader-cache-prune)

    # 5. Activated generation manifest snapshot exported without internal/derived fields
    (activatedText != null)
    (activatedDoc.theme.palette == "alabaster-ink")
    (activatedDoc.desktop.profile == "reduced-motion")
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
  echo "PASS: Desktop experience, declarative multi-monitor layout, and shader cache quota verified." > "$out"
''
