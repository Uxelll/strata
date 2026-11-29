# StrataOS Desktop Application Integration: Installs Zero-GUI Polkit Helper (`strata-priv-helper`)
# on all systems, and Native GPUI `strata-desktop` Control Center & Installer on desktop profiles.
{ config, lib, pkgs, strataDiskoPkg ? null, ... }:

let
  # Pass the identical `diskoPkg` used by `flake.nix` & `modules/iso.nix` so
  # `strata-desktop` and `strata-priv-helper` share the EXACT same `/nix/store`
  # derivation hash and are substituted directly from the host store during
  # `nixos-install` instead of being recompiled from scratch.
  strataPkgs = import ../nix/packages.nix {
    inherit pkgs;
    diskoPkg = strataDiskoPkg;
  };
  contract = import ./contract.nix;
  cfg = config.strata;
  activatedManifest = {
    inherit (cfg)
      schemaVersion
      edition
      hostname
      username
      timezone
      locale
      formatsLocale
      profile
      keyboard
      theme
      hardware
      security
      features
      network
      performance
      persistence
      recovery
      selfHeal
      orchestration
      resilience
      extraUsers
      extraPackages
      ;
    desktop = {
      inherit (cfg.desktop)
        profile
        audioProfile
        kdeConnect
        nightLight
        monitors
        ;
    };
    storage = {
      inherit (cfg.storage)
        disk
        encryption
        smartd
        tpm2Unlock
        tmpfsRootSize
        tmpfsTmpSize
        zramPercent
        zramMaxGiB
        btrfsAutoBalance
        intelligence
        ;
    };
  };
in
{
  config = {
    environment.systemPackages = [
      strataPkgs.strata-priv-helper
    ] ++ lib.optional cfg.desktop.enable strataPkgs.strata-desktop;

    environment.pathsToLink = [
      "/share/polkit-1"
    ] ++ lib.optionals cfg.desktop.enable [
      "/share/applications"
      "/share/icons"
    ];

    environment.etc."strata/contract.json".text = builtins.toJSON contract;
    environment.etc."strata/edition".text = "${cfg.edition}\n";
    environment.etc."strata/activated-manifest.json".text = builtins.toJSON activatedManifest;
  };
}
