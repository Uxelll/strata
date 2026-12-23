{
  description = "Ebb: a NixOS that keeps what you chose and forgets the rest";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      each = f: lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (system: f nixpkgs.legacyPackages.${system});
      # What an installed machine needs to rebuild itself.
      source = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [ ./flake.nix ./flake.lock ./Cargo.toml ./Cargo.lock ./src ./nix ./template ];
      };
    in
    {
      nixosModules.default = ./nix/module.nix;

      packages = each (pkgs: rec {
        default = ebb;
        ebb = pkgs.callPackage ./nix/package.nix { };
        installer = pkgs.callPackage ./nix/installer.nix { inherit source; };
      });

      apps = each (pkgs: {
        install = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.installer;
        };
      });

      checks = each (pkgs:
        let
          system = pkgs.stdenv.hostPlatform.system;
          vm = {
            inherit pkgs;
            module = self.nixosModules.default;
            installer = self.packages.${system}.installer;
          };
        in
        {
          inherit (self.packages.${system}) ebb;
          inherit (import ./tests vm) install keeping dropping history encrypted;
          template = import ./tests/template.nix { inherit pkgs lib self; };
        });

      devShells = each (pkgs: {
        default = pkgs.mkShell { packages = with pkgs; [ cargo rustc clippy rustfmt rust-analyzer shellcheck ]; };
      });
    };
}
