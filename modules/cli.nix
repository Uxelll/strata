# StrataOS Control Plane Integration: Installs Native Compiled `strata`, `strata-install`,
# `strata-theme`, Man Pages, Shell Completions, and System Contract Metadata.
{ pkgs, ... }:

let
  strataPkgs = import ../nix/packages.nix { inherit pkgs; };
  contract = import ./contract.nix;
in
{
  config = {
    environment.systemPackages = [
      strataPkgs.strata-cli
    ];

    environment.etc."strata/contract.json".text = builtins.toJSON contract;
  };
}
