{
  description = "@HOST@";

  inputs = {
    # Ebb is a copy in this directory, so this configuration depends on nothing
    # but nixpkgs. `nix flake update` brings in new packages.
    ebb.url = "path:./ebb";
    nixpkgs.follows = "ebb/nixpkgs";
  };

  outputs = { nixpkgs, ebb, ... }: {
    nixosConfigurations."@HOST@" = nixpkgs.lib.nixosSystem {
      modules = [
        ebb.nixosModules.default
        ./hardware.nix
        ./disk.nix
        ./desktop.nix
        ./configuration.nix
      ];
    };
  };
}
