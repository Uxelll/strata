{
  description = "StrataOS Origin — A lightweight, reproducible Linux desktop with built-in rollbacks";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

    disko = {
      url = "github:nix-community/disko";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, disko, ... }:
    let
      supportedSystems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;
      pkgsFor = system: import nixpkgs {
        inherit system;
        config.allowUnfree = true;
      };
      strataLib = import ./nix/lib.nix { inherit nixpkgs disko; };
      tackPins = import ./nix/tack-pins.nix { lib = nixpkgs.lib; };
      strataModule = strataLib.strataModule;
      strataPackagesFor = system:
        let
          pkgs = pkgsFor system;
          diskoPkg = disko.packages.${system}.disko;
        in
        import ./nix/packages.nix { inherit pkgs diskoPkg; };

      defaultSystem = "x86_64-linux";
      uiFor = pkgs: {
        packages = with pkgs; [
          bubblewrap xvfb-run xdotool xclip tesseract imagemagick mesa dejavu_fonts python3
        ];
        STRATA_TEST_FONTS = pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; };
        STRATA_TEST_ICD = "${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json";
      };
      defaultManifestPath =
        if builtins.pathExists ./manifest.json
        then ./manifest.json
        else ./manifest.example.json;
      originManifestPath =
        if builtins.pathExists ./manifest.json
        then ./manifest.json
        else ./manifest.origin.json;
    in
    {
      lib = strataLib // {
        inherit tackPins;
      };

      overlays = {
        tack-pins = tackPins.overlay;
      };

      nixosModules = {
        default = strataModule;
        strata = strataModule;
      };

      nixosConfigurations = {
        # ── Flagship StrataOS Origin Configurations ──────────────────────────
        strata-origin = strataLib.mkStrataSystem {
          system = defaultSystem;
          manifestFile = originManifestPath;
          strata = {
            edition = "origin";
          };
          modules =
            if builtins.pathExists ./hardware-configuration.nix
            then [ ./hardware-configuration.nix ]
            else [ ];
        };

        strata-origin-gnome = strataLib.mkStrataSystem {
          system = defaultSystem;
          manifestFile = ./manifest.origin.json;
          strata = {
            edition = "origin";
            desktop.environment = "gnome";
            storage.disk = "/dev/vda";
            storage.encryption = false;
          };
        };

        strata-origin-laptop = strataLib.mkStrataSystem {
          system = defaultSystem;
          strata = {
            edition = "origin";
            hostname = "strata-origin-laptop";
            username = "user";
            profile = "laptop";
            theme.palette = "origin-stone";
            storage = {
              disk = "/dev/nvme0n1";
              encryption = true;
            };
            hardware.gpu = [ "intel" ];
          };
        };

        strata-origin-daylight = strataLib.mkStrataSystem {
          system = defaultSystem;
          strata = {
            edition = "origin";
            hostname = "strata-origin-daylight";
            username = "user";
            profile = "desktop";
            theme.palette = "origin-linen";
            storage = {
              disk = "/dev/nvme0n1";
              encryption = true;
            };
          };
        };

        strata-origin-server = strataLib.mkStrataSystem {
          system = defaultSystem;
          strata = {
            edition = "origin";
            hostname = "strata-origin-server";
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

        strata-origin-arm64 = strataLib.mkStrataSystem {
          system = "aarch64-linux";
          strata = {
            edition = "origin";
            hostname = "strata-origin-arm64";
            username = "admin";
            profile = "server";
            storage.disk = "/dev/vda";
          };
        };

        strata-origin-iso-lite = nixpkgs.lib.nixosSystem {
          system = defaultSystem;
          modules = [
            (import ./modules/iso.nix {
              inherit nixpkgs disko self;
              edition = "origin";
              session = "cage";
            })
            {
              # Fast dev/test ISO: minimal cage Wayland kiosk, no offline store seed,
              # and fast zstd compression for quick rebuilds and VM iteration.
              isoImage.squashfsCompression = "zstd -Xcompression-level 1";
            }
          ];
        };

        strata-origin-iso = nixpkgs.lib.nixosSystem {
          system = defaultSystem;
          modules = [
            (import ./modules/iso.nix {
              inherit nixpkgs disko self;
              edition = "origin";
              session = "plasma";
              offlineSeed = (strataLib.mkStrataSystem {
                system = defaultSystem;
                manifestFile = ./manifest.origin.json;
                strata.edition = "origin";
              }).config.system.build.toplevel;
            })
          ];
        };

        # ── Standard StrataOS 2.0 Configurations (Full Compatibility) ───────
        strata = strataLib.mkStrataSystem {
          system = defaultSystem;
          manifestFile = defaultManifestPath;
          modules =
            if builtins.pathExists ./hardware-configuration.nix
            then [ ./hardware-configuration.nix ]
            else [ ];
        };

        strata-arm64 = strataLib.mkStrataSystem {
          system = "aarch64-linux";
          strata = {
            hostname = "strata-arm64";
            username = "admin";
            profile = "server";
            storage.disk = "/dev/vda";
            security.hardening = "standard";
          };
        };

        strata-laptop = strataLib.mkStrataSystem {
          system = defaultSystem;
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
          system = defaultSystem;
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
          system = defaultSystem;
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
          system = defaultSystem;
          strata = {
            hostname = "strata-daylight";
            username = "user";
            profile = "desktop";
            theme.palette = "alabaster-ink";
            storage.disk = "/dev/nvme0n1";
          };
        };

        strata-server = strataLib.mkStrataSystem {
          system = defaultSystem;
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
          system = defaultSystem;
          modules = [
            (import ./modules/iso.nix { inherit nixpkgs disko self; })
          ];
        };
      };

      packages = forAllSystems (system:
        let
          pkgs = pkgsFor system;
          strataPackages = strataPackagesFor system;
        in
        strataPackages // {
          disko = disko.packages.${system}.disko;
          hook-python = pkgs.python3;
          test-core = strataPackages.strata-priv-helper.overrideAttrs (_: { doCheck = true; });
          vm-test-stateless = import ./tests/vm-stateless.nix {
            inherit pkgs strataModule;
          };
          vm-test-ui = import ./tests/vm-ui.nix {
            inherit pkgs;
            ui = uiFor pkgs;
            desktop = strataPackages.strata-desktop;
          };
        } // nixpkgs.lib.optionalAttrs (system == defaultSystem) {
          iso = self.nixosConfigurations.strata-iso.config.system.build.isoImage;
          origin-iso = self.nixosConfigurations.strata-origin-iso.config.system.build.isoImage;
          origin-iso-lite = self.nixosConfigurations.strata-origin-iso-lite.config.system.build.isoImage;
        }
      );

      apps = forAllSystems (system:
        let
          pkgs = pkgsFor system;
          strataPackages = strataPackagesFor system;
        in
        {
          default = {
            type = "app";
            program = "${strataPackages.strata-desktop}/bin/strata-desktop";
          };
          origin = {
            type = "app";
            program = "${pkgs.writeShellScript "strata-origin-app" ''
              export STRATA_EDITION=origin
              exec "${strataPackages.strata-desktop}/bin/strata-desktop" "$@"
            ''}";
          };
          install = {
            type = "app";
            program = "${pkgs.writeShellScript "strata-install-app" ''
              export STRATA_INSTALLER_MODE=1
              export STRATA_EDITION="''${STRATA_EDITION:-origin}"
              exec "${strataPackages.strata-desktop}/bin/strata-desktop" "$@"
            ''}";
          };
          install-origin = {
            type = "app";
            program = "${pkgs.writeShellScript "strata-install-origin-app" ''
              export STRATA_INSTALLER_MODE=1
              export STRATA_EDITION=origin
              exec "${strataPackages.strata-desktop}/bin/strata-desktop" "$@"
            ''}";
          };
          strata-desktop = {
            type = "app";
            program = "${strataPackages.strata-desktop}/bin/strata-desktop";
          };
        }
      );

      checks = forAllSystems (system:
        import ./checks {
          inherit nixpkgs disko;
          pkgs = pkgsFor system;
        }
      );

      formatter = forAllSystems (system: (pkgsFor system).nixfmt);

      devShells = forAllSystems (system:
        let
          pkgs = pkgsFor system;
          ui = uiFor pkgs;
        in
        {
          validation = pkgs.mkShell {
            packages = with pkgs; [ cargo rustc clippy git shellcheck jq python3 just deadnix ruff ];
            inherit ((strataPackagesFor system).strata-priv-helper)
              STRATA_CONTRACT_JSON STRATA_MANIFEST_EXAMPLE_JSON STRATA_MANIFEST_ORIGIN_JSON;
          };
          default = pkgs.mkShell {
            inherit (ui) STRATA_TEST_FONTS STRATA_TEST_ICD;
            packages = ui.packages ++ (with pkgs; [
              rustc
              rust-analyzer
              gdb
              lldb
              strace
              lsof
              perf
              qemu
              cargo
              clippy
              rustfmt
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
              deadnix
              ruff
              jq
              mkpasswd
              hyperfine
              just
              disko.packages.${system}.disko
            ]);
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
            STRATA_APPSTREAM = import ./nix/appstream.nix { inherit pkgs; };
            STRATA_CURL = "${pkgs.curl}/bin/curl";
            STRATA_TACK_READER = (strataPackagesFor system).strata-desktop.STRATA_TACK_READER;
            STRATA_MANIFEST_EXAMPLE_JSON = "${./manifest.example.json}";
            STRATA_MANIFEST_ORIGIN_JSON = "${./manifest.origin.json}";
          };
        }
      );
    };
}
