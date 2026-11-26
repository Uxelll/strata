{
  description = "StrataOS — Next-Generation Stateless, Reproducible, High-Performance Linux Distribution";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

    disko = {
      url = "github:nix-community/disko";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, disko, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        config.allowUnfree = true;
      };
      strataLib = import ./nix/lib.nix { inherit nixpkgs disko; };
      strataModule = strataLib.strataModule;
      diskoPkg = disko.packages.${system}.disko;
      strataPackages = import ./nix/packages.nix { inherit pkgs diskoPkg; };

      defaultManifestPath =
        if builtins.pathExists ./manifest.json
        then ./manifest.json
        else ./manifest.example.json;
    in
    {
      lib = strataLib;

      nixosModules = {
        default = strataModule;
        strata = strataModule;
      };

      nixosConfigurations = {
        strata = strataLib.mkStrataSystem {
          inherit system;
          manifestFile = defaultManifestPath;
          modules =
            if builtins.pathExists ./hardware-configuration.nix
            then [ ./hardware-configuration.nix ]
            else [ ];
        };

        strata-laptop = strataLib.mkStrataSystem {
          inherit system;
          strata = {
            hostname = "strata-laptop";
            username = "user";
            profile = "laptop";
            theme.palette = "nordic-aurora";
            storage = {
              disk = "/dev/nvme0n1";
              encryption = true;
            };
            hardware.gpu = [ "intel" ];
          };
        };

        strata-gaming = strataLib.mkStrataSystem {
          inherit system;
          strata = {
            hostname = "strata-gaming";
            username = "user";
            profile = "gaming";
            theme.palette = "carbon-violet";
            storage = {
              disk = "/dev/nvme0n1";
              encryption = true;
            };
            hardware.gpu = [ "amd" ];
            features.gaming = true;
          };
        };

        strata-workstation = strataLib.mkStrataSystem {
          inherit system;
          strata = {
            hostname = "strata-workstation";
            username = "user";
            profile = "workstation";
            theme.palette = "titanium-amber";
            storage = {
              disk = "/dev/nvme0n1";
              encryption = true;
            };
            hardware.kernel = "lts";
            features.containers = true;
            persistence.preset = "developer";
          };
        };

        strata-daylight = strataLib.mkStrataSystem {
          inherit system;
          strata = {
            hostname = "strata-daylight";
            username = "user";
            profile = "desktop";
            theme.palette = "alabaster-ink";
            storage.disk = "/dev/nvme0n1";
          };
        };

        strata-server = strataLib.mkStrataSystem {
          inherit system;
          strata = {
            hostname = "strata-server";
            username = "admin";
            profile = "server";
            storage.disk = "/dev/vda";
            security = {
              hardening = "strict";
              ssh = {
                enable = true;
                passwordAuthentication = false;
                authorizedKeys = [
                  "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGb4f1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0 admin@strata"
                ];
              };
            };
          };
        };

        strata-iso = nixpkgs.lib.nixosSystem {
          inherit system;
          modules = [
            (import ./modules/iso.nix { inherit nixpkgs disko self; })
          ];
        };
      };

      packages.${system} = strataPackages // {
        disko = disko.packages.${system}.disko;
        iso = self.nixosConfigurations.strata-iso.config.system.build.isoImage;
        vm-test-stateless = import ./tests/vm-stateless.nix {
          inherit pkgs strataModule;
        };
      };

      apps.${system} = {
        default = {
          type = "app";
          program = "${strataPackages.strata-desktop}/bin/strata-desktop";
        };
        install = {
          type = "app";
          program = "${pkgs.writeShellScript "strata-install-app" ''
            export STRATA_INSTALLER_MODE=1
            exec "${strataPackages.strata-desktop}/bin/strata-desktop" "$@"
          ''}";
        };
        strata-desktop = {
          type = "app";
          program = "${strataPackages.strata-desktop}/bin/strata-desktop";
        };
      };

      checks.${system} = import ./checks {
        inherit nixpkgs disko pkgs;
      };

      formatter.${system} = pkgs.nixfmt;

      devShells.${system}.default = pkgs.mkShell {
        packages = with pkgs; [
          rustc
          cargo
          gcc
          pkg-config
          cmake
          vulkan-loader
          libxkbcommon
          wayland
          libxcb
          libx11
          libxext
          libxi
          fontconfig
          freetype
          libglvnd
          openssl
          shellcheck
          jq
          mkpasswd
          hyperfine
          python3
          just
          disko.packages.${system}.disko
        ];
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (with pkgs; [
          vulkan-loader
          libxkbcommon
          wayland
          libxcb
          libx11
          libxext
          libxi
          fontconfig
          freetype
          libglvnd
          openssl
        ]);
        STRATA_CONTRACT_JSON = "${pkgs.writeText "strata-contract.json" (builtins.toJSON strataLib.contract)}";
        STRATA_THEMES_JSON = "${pkgs.writeText "strata-themes.json" strataLib.assets.themesJson}";
        STRATA_MANIFEST_EXAMPLE_JSON = "${./manifest.example.json}";
      };
    };
}
