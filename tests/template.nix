# Evaluates the configurations the installer writes, for every desktop.
{ pkgs, lib, self }:
let
  fill = lib.replaceStrings [ "@HOST@" "@USER@" "@TIMEZONE@" "@RELEASE@" ] [ "box" "ada" "UTC" lib.trivial.release ];
  evaluate = desktop: (lib.nixosSystem {
    modules = [
      self.nixosModules.default
      # Evaluated as text, because importing a built file would need a build.
      (import (builtins.toFile "configuration.nix" (fill (builtins.readFile ../template/configuration.nix))))
      ../template/${desktop}.nix
      {
        nixpkgs.hostPlatform = pkgs.stdenv.hostPlatform.system;
        boot.initrd.luks.devices.ebb.device = "/dev/disk/by-label/crypt";
        ebb.device = "/dev/mapper/ebb";
        fileSystems."/boot" = { device = "/dev/disk/by-label/EBB-BOOT"; fsType = "vfat"; };
      }
    ];
  }).config;
  # The systems are only evaluated, not built.
  report = desktop:
    let config = evaluate desktop; in ''
      echo ${desktop} ${builtins.unsafeDiscardStringContext config.system.build.toplevel.drvPath}
      cat ${config.environment.etc."ebb/keep".source}
    '';
in
pkgs.runCommand "ebb-template" { } ''
  { ${lib.concatMapStrings report [ "plasma" "gnome" "none" ]} } | tee $out
''
