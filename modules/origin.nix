{ config, lib, ... }:

let
  mkOriginDefault = lib.mkOverride 1200;
in
{
  config = lib.mkIf (config.strata.edition == "origin") {
    system.nixos.distroName = lib.mkOverride 900 "StrataOS Origin";
    system.nixos.distroId = lib.mkOverride 900 "strata-origin";

    strata = {
      theme.palette = mkOriginDefault "origin-stone";
      persistence.preset = mkOriginDefault "minimal";
      security.firewall = mkOriginDefault true;
      security.apparmor = mkOriginDefault true;
      orchestration.enable = mkOriginDefault true;
      recovery.enable = mkOriginDefault true;
      recovery.preRebuildSnapshot = mkOriginDefault true;
      features.flatpak = mkOriginDefault false;
      desktop.kdeConnect = mkOriginDefault false;
    };
  };
}
