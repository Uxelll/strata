# StrataOS Desktop Application Integration: Installs Zero-GUI Polkit Helper (`strata-priv-helper`)
# on all systems, and Native GTK 4 `strata-desktop` Control Center & Installer on desktop profiles.
{ config, lib, pkgs, ... }:

let
  strataPkgs = import ../nix/packages.nix { inherit pkgs; };
  contract = import ./contract.nix;
  cfg = config.strata;
  activatedManifest = {
    inherit (cfg)
      schemaVersion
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
    environment.etc."strata/activated-manifest.json".text = builtins.toJSON activatedManifest;
  };
}
