# StrataOS Automated Verification & Quality Assurance Check Suite (Zero-IFD).
{ nixpkgs, disko, pkgs }:

let
  inherit (nixpkgs) lib;
  baseStrataLib = import ../nix/lib.nix { inherit nixpkgs disko; };
  strataLib = baseStrataLib // {
    mkStrataSystem = args:
      baseStrataLib.mkStrataSystem ({ system = pkgs.stdenv.hostPlatform.system; } // args);
  };
in
{
  origin = import ./origin.nix { inherit lib strataLib pkgs; };
  stateless = import ./stateless.nix { inherit lib strataLib pkgs; };
  storage = import ./storage.nix { inherit lib strataLib pkgs; };
  performance = import ./performance.nix { inherit lib strataLib pkgs; };
  network = import ./network.nix { inherit lib strataLib pkgs; };
  security = import ./security.nix { inherit lib strataLib pkgs; };
  desktop = import ./desktop.nix { inherit lib strataLib pkgs; };
  design-system = import ./design-system.nix { inherit lib strataLib pkgs; };
  intelligence = import ./intelligence.nix { inherit lib strataLib pkgs; };
  orchestration = import ./orchestration.nix { inherit lib strataLib pkgs; };
  resilience = import ./resilience.nix { inherit lib strataLib pkgs; };
  matrix = import ./matrix.nix { inherit lib strataLib pkgs; };
  app = import ./app.nix { inherit pkgs; diskoPkg = disko.packages.${pkgs.stdenv.hostPlatform.system}.disko; };
}
