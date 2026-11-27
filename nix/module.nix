# StrataOS Composite NixOS Module (Disko + StrataOS Core/Stateless/Performance/Security/Desktop).
{ disko }:
{ pkgs, ... }:

{
  _module.args.strataDiskoPkg = disko.packages.${pkgs.stdenv.hostPlatform.system}.disko;

  imports = [
    disko.nixosModules.disko
    ../modules/default.nix
  ];
}
