# StrataOS Origin Edition Verification Check:
# Verifies Origin identity, privacy-first defaults, quiet runtime posture,
# zero-telemetry browser/desktop hygiene, manifest.origin.json validity,
# headless server purity, and full user override sovereignty.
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

  originOverrideCfg = (strataLib.mkStrataSystem {
    strata = {
      edition = "origin";
      hostname = "origin-custom";
      profile = "laptop";
      storage.disk = "/dev/nvme0n1";
      storage.encryption = true;
      theme.palette = "origin-linen";
      network.dns = "mullvad";
      features.flatpak = true;
      selfHeal.enable = true;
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
  originPosture = builtins.fromJSON originDesktopCfg.environment.etc."strata/origin-posture.json".text;
  firefoxPolicies = builtins.fromJSON originDesktopCfg.environment.etc."firefox/policies/policies.json".text;
  pkgNames = cfg: map (p: p.pname or (p.name or "")) cfg.environment.systemPackages;
  mountWants = cfg: map (m: m.where) cfg.systemd.mounts;

  assertions = [
    # 0. All Origin evaluation targets pass all contract assertions cleanly
    (failedAssertions originDesktopCfg == [ ])
    (failedAssertions originOverrideCfg == [ ])
    (failedAssertions originServerCfg == [ ])
    (failedAssertions originManifestCfg == [ ])

    # 1. StrataOS Origin product identity & metadata exports
    (originDesktopCfg.strata.edition == "origin")
    (originDesktopCfg.system.nixos.distroName == "StrataOS Origin")
    (originDesktopCfg.system.nixos.distroId == "strata-origin")
    (originDesktopCfg.environment.etc."strata/edition".text == "origin\n")
    (originActivated.edition == "origin")
    (originPosture.edition == "origin")
    (originPosture.ephemeralRoot == true)
    (originPosture.encryptedDns == true)
    (originPosture.authenticatedTime == true)
    (originPosture.mandatoryAccessControl == true)
    (originPosture.quietBackground == true)
    (originPosture.persistencePreset == "minimal")

    # 2. Signature Origin palette & ephemeral persistence purity
    (originDesktopCfg.strata.theme.palette == "origin-stone")
    (originDesktopCfg.strata.persistence.preset == "minimal")
    (!(builtins.elem "/var/lib/flatpak" (mountWants originDesktopCfg)))
    (originDesktopCfg.strata.features.flatpak == false)
    (originDesktopCfg.services.flatpak.enable == false)
    (originDesktopCfg.strata.desktop.kdeConnect == false)

    # 3. Privacy-first networking: Quad9 + strict DoT + strict DNSSEC + MAC rand + Chrony NTS
    (originDesktopCfg.strata.network.dns == "quad9")
    (originDesktopCfg.strata.network.dnsOverTls == "strict")
    (originDesktopCfg.strata.network.dnssec == "strict")
    (originDesktopCfg.services.resolved.enable == true)
    (originDesktopCfg.services.resolved.settings.Resolve.DNSOverTLS == "yes")
    (originDesktopCfg.services.resolved.settings.Resolve.DNSSEC == "yes")
    (originDesktopCfg.networking.networkmanager.wifi.scanRandMacAddress == true)
    (originDesktopCfg.networking.networkmanager.wifi.macAddress == "random")
    (originDesktopCfg.services.chrony.enable == true)
    (originDesktopCfg.services.chrony.enableNTS == true)
    (originDesktopCfg.services.timesyncd.enable == false)
    (originDesktopCfg.services.avahi.enable == false)

    # 4. Focused security & quiet runtime (zero periodic strata-watch polling, passive cgroups + snapshots active)
    (originDesktopCfg.security.apparmor.enable == true)
    (originDesktopCfg.networking.firewall.enable == true)
    (originDesktopCfg.services.openssh.enable == false)
    (originDesktopCfg.strata.selfHeal.enable == false)
    (!(originDesktopCfg.systemd.timers ? strata-watch))
    (!(originDesktopCfg.systemd.services ? strata-watch))
    (originDesktopCfg.strata.resilience.enable == false)
    (!(originDesktopCfg.systemd.services ? strata-post-activation-verify))
    (originDesktopCfg.strata.orchestration.enable == true)
    (originDesktopCfg.systemd.slices ? strata-background)
    (originDesktopCfg.strata.recovery.enable == true)
    (originDesktopCfg.systemd.timers ? strata-persist-snapshot)

    # 5. Zero-telemetry Firefox & KDE Plasma desktop hygiene
    (firefoxPolicies.policies.DisableTelemetry == true)
    (firefoxPolicies.policies.DisablePocket == true)
    (firefoxPolicies.policies.DisableFirefoxStudies == true)
    (firefoxPolicies.policies.HttpsOnlyMode == "force_enabled")
    (firefoxPolicies.policies.DNSOverHTTPS.Enabled == false)
    (lib.hasInfix "FeedbackLevel=0" originDesktopCfg.environment.etc."xdg/PlasmaUserFeedback".text)

    # 6. Full user override sovereignty over Origin defaults
    (originOverrideCfg.strata.edition == "origin")
    (originOverrideCfg.strata.theme.palette == "origin-linen")
    (lib.hasInfix "gtk-application-prefer-dark-theme=0" originOverrideCfg.environment.etc."xdg/gtk-3.0/settings.ini".text)
    (originOverrideCfg.strata.network.dns == "mullvad")
    (originOverrideCfg.strata.features.flatpak == true)
    (originOverrideCfg.services.flatpak.enable == true)
    (originOverrideCfg.strata.selfHeal.enable == true)
    (originOverrideCfg.systemd.timers ? strata-watch)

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
  echo "PASS: StrataOS Origin identity, privacy-first defaults, quiet runtime, browser hygiene, and override sovereignty verified." > "$out"
''
