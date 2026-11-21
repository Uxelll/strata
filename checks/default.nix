# StrataOS Automated Verification & Quality Assurance Check Suite (Zero-IFD).
{ nixpkgs, disko, pkgs }:

let
  inherit (nixpkgs) lib;
  strataLib = import ../nix/lib.nix { inherit nixpkgs disko; };
in
{
  stateless = import ./stateless.nix { inherit lib strataLib pkgs; };
  storage = import ./storage.nix { inherit lib strataLib pkgs; };
  performance = import ./performance.nix { inherit lib strataLib pkgs; };
  network = import ./network.nix { inherit lib strataLib pkgs; };
  security = import ./security.nix { inherit lib strataLib pkgs; };
  desktop = import ./desktop.nix { inherit lib strataLib pkgs; };
  design-system = import ./design-system.nix { inherit lib strataLib pkgs; };
  matrix = import ./matrix.nix { inherit lib strataLib pkgs; };
  app = import ./app.nix { inherit pkgs; diskoPkg = disko.packages.${pkgs.stdenv.hostPlatform.system}.disko; };
}
