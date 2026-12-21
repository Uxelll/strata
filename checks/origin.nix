# StrataOS Origin Edition Verification Check:
# Verify edition identity, network defaults, desktop services and explicit overrides.
{ lib, strataLib, pkgs }:

let
  originDesktopCfg = (strataLib.mkStrataSystem {
    strata = {
      edition = "origin";
      hostname = "origin-desk";
      profile = "desktop";
      storage.disk = "/dev/nvme0n1";
    };
  }).config;

  originGnomeCfg = (strataLib.mkStrataSystem {
    strata = {
      edition = "origin";
      desktop.environment = "gnome";
      storage.disk = "/dev/vda";
    };
  }).config;

  originOverrideCfg = (strataLib.mkStrataSystem {
    modules = [ { programs.strataSuite = { projectTools = true; appImages = false; }; } ];
    strata = {
      edition = "origin";
      hostname = "origin-custom";
      profile = "laptop";
      storage.disk = "/dev/nvme0n1";
      storage.encryption = true;
      theme.palette = "origin-linen";
      network.dns = "mullvad";
      network.dnsOverTls = "strict";
      network.dnssec = "strict";
      network.macRandomization = true;
      network.nts = true;
      features.flatpak = true;
      # Old manifests must not reactivate retired services.
      selfHeal.enable = true;
      resilience.enable = true;
      security.runtimeAudit = true;
      orchestration.deferMaintenancePsiLimit = 12;
    };
  }).config;

  originServerCfg = (strataLib.mkStrataSystem {
    strata = {
      edition = "origin";
      hostname = "origin-srv";
      username = "admin";
      profile = "server";
      storage.disk = "/dev/vda";
    };
  }).config;

  originManifestCfg = (strataLib.mkStrataSystem {
    manifestFile = ../manifest.origin.json;
  }).config;

  failedAssertions = cfg:
    map (a: a.message) (builtins.filter (a: !a.assertion) cfg.assertions);

  originActivated = builtins.fromJSON originDesktopCfg.environment.etc."strata/activated-manifest.json".text;
  pkgNames = cfg: map (p: p.pname or (p.name or "")) cfg.environment.systemPackages;
  mountWants = cfg: map (m: m.where) cfg.systemd.mounts;

  assertions = [
    (!(originOverrideCfg.strata.security ? runtimeAudit))
    (!(originOverrideCfg.strata.orchestration ? deferMaintenancePsiLimit))
    (!(originOverrideCfg.systemd.timers ? strata-watch))
    (!(originOverrideCfg.systemd.services ? strata-post-activation-verify))
    # 0. All Origin evaluation targets pass all contract assertions cleanly
    (failedAssertions originDesktopCfg == [ ])
    (failedAssertions originGnomeCfg == [ ])
    (originGnomeCfg.services.desktopManager.gnome.enable)
    (!originGnomeCfg.services.gnome.evolution-data-server.enable)
    (failedAssertions originOverrideCfg == [ ])
    (failedAssertions originServerCfg == [ ])
    (failedAssertions originManifestCfg == [ ])

    # 1. StrataOS Origin product identity & metadata exports
    (originDesktopCfg.strata.edition == "origin")
    (originDesktopCfg.system.nixos.distroName == "StrataOS Origin")
    (originDesktopCfg.system.nixos.distroId == "strata-origin")
    (originDesktopCfg.environment.etc."strata/edition".text == "origin\n")
    (originActivated.edition == "origin")
    (!(originDesktopCfg.environment.etc ? "strata/origin-posture.json"))

    # 2. Signature Origin palette & ephemeral persistence purity
    (originDesktopCfg.strata.theme.palette == "origin-stone")
    (originDesktopCfg.strata.persistence.preset == "minimal")
    (!(builtins.elem "/var/lib/flatpak" (mountWants originDesktopCfg)))
    (!((builtins.fromJSON originDesktopCfg.environment.etc."strata/builtins.json".text) ? ripgrep))
    (!((builtins.fromJSON originDesktopCfg.environment.etc."strata/builtins.json".text) ? mpv))
    (originDesktopCfg.strata.features.flatpak == false)
    (originDesktopCfg.services.flatpak.enable == false)
    (!(originDesktopCfg.systemd.services ? strata-flatpak-flathub))
    (originDesktopCfg.strata.desktop.kdeConnect == false)
    (!originDesktopCfg.programs.kde-pim.enable)
    (lib.intersectLists [
      "kmail" "kontact" "merkuro" "akonadiconsole" "discover" "qrca"
      "mpv" "imv" "fzf" "playerctl" "wget" "btop" "fastfetch" "ripgrep" "fd" "tree" "neovim"
    ] (pkgNames originDesktopCfg) == [ ])

    # 3. Use the same resolver defaults in both editions.
    (originActivated.network.dns == "system")
    (originManifestCfg.strata.network.dns == "system")
    (originDesktopCfg.services.resolved.enable == true)
    (originDesktopCfg.services.resolved.settings.Resolve.DNSOverTLS == "opportunistic")
    (originDesktopCfg.services.resolved.settings.Resolve.DNSSEC == "allow-downgrade")
    (!originDesktopCfg.strata.network.macRandomization)
    (!originDesktopCfg.strata.network.nts)

    # 4. Focused security & quiet runtime (zero periodic strata-watch polling, passive cgroups + snapshots active)
    (originDesktopCfg.security.apparmor.enable == true)
    (originDesktopCfg.networking.firewall.enable == true)
    (originDesktopCfg.services.openssh.enable == false)
    (!(originDesktopCfg.systemd.timers ? strata-watch))
    (!(originDesktopCfg.systemd.services ? strata-watch))
    (!(originDesktopCfg.systemd.services ? strata-post-activation-verify))
    (originDesktopCfg.strata.orchestration.enable == true)
    (originDesktopCfg.systemd.slices ? strata-background)
    (originDesktopCfg.strata.recovery.enable == true)
    (originDesktopCfg.systemd.timers ? strata-persist-snapshot)

    # 5. Leave browser and desktop preferences to the user.
    (!(originDesktopCfg.environment.etc ? "firefox/policies/policies.json"))
    (!(originDesktopCfg.environment.etc ? "xdg/PlasmaUserFeedback"))

    # 6. Full user override sovereignty over Origin defaults
    (originOverrideCfg.strata.edition == "origin")
    (originOverrideCfg.strata.theme.palette == "origin-linen")
    (lib.hasInfix "gtk-application-prefer-dark-theme=0" originOverrideCfg.environment.etc."xdg/gtk-3.0/settings.ini".text)
    (originOverrideCfg.strata.network.dns == "mullvad")
    (originOverrideCfg.services.resolved.settings.Resolve.DNSOverTLS == "yes")
    (originOverrideCfg.services.resolved.settings.Resolve.DNSSEC == "yes")
    (originOverrideCfg.networking.networkmanager.wifi.macAddress == "random")
    (originOverrideCfg.services.chrony.enableNTS == true)
    (originOverrideCfg.strata.features.flatpak == true)
    (originOverrideCfg.services.flatpak.enable == true)
    (originOverrideCfg.systemd.services ? strata-flatpak-flathub)
    (originOverrideCfg.systemd.services.strata-flatpak-flathub.serviceConfig.User == originOverrideCfg.strata.username)
    (lib.hasInfix "remote-add --user" originOverrideCfg.systemd.services.strata-flatpak-flathub.script)
    (!originOverrideCfg.programs.appimage.enable)
    (originOverrideCfg.programs.direnv.enable)
    ((builtins.fromJSON originOverrideCfg.environment.etc."strata/builtins.json".text).devenv == "Project environments")

    # 7. Headless Origin server purity (no GUI or browser policies)
    (originServerCfg.strata.desktop.enable == false)
    (!(originServerCfg.environment.etc ? "firefox/policies/policies.json"))
    (builtins.elem "strata-priv-helper" (pkgNames originServerCfg))
    (!(builtins.elem "strata-desktop" (pkgNames originServerCfg)))

    # 8. Canonical manifest.origin.json parity
    (originManifestCfg.strata.edition == "origin")
    (originManifestCfg.strata.theme.palette == "origin-stone")
    (originManifestCfg.strata.storage.encryption == true)
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-origin" { } ''
  echo "PASS: Origin identity, defaults and overrides verified." > "$out"
''
