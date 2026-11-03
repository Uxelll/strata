# StrataOS Composite NixOS Module (Disko + StrataOS Core/Stateless/Performance/Security/Desktop).
{ disko }:
{ ... }:

{
  imports = [
    disko.nixosModules.disko
    ../modules/default.nix
  ];
}
