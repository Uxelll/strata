# StrataOS Pure-Nix System Builder & Architectural Helpers.
{ nixpkgs, disko }:

let
  inherit (nixpkgs) lib;
  contract = import ../modules/contract.nix;
  palettePool = import ../modules/design/palette-pool.nix;
  themes = import ../modules/design/themes.nix { pool = palettePool; };
  assets = import ../modules/design/assets.nix { inherit lib; pool = palettePool; inherit themes; };
  seeds = import ../modules/design/seeds.nix;
  strataModule = import ./module.nix { inherit disko; };

  # Strip installer-only transient keys (`password`, `passwordHash`) before feeding into `options.strata`.
  sanitizeManifestAttrs = raw:
    builtins.removeAttrs raw [ "password" "passwordHash" ];

  fromManifestFile = path:
    sanitizeManifestAttrs (builtins.fromJSON (builtins.readFile path));

  mkStrataSystem = {
    system ? "x86_64-linux",
    strata ? { },
    manifestFile ? null,
    modules ? [ ],
  }:
  let
    manifestAttrs =
      if manifestFile != null && builtins.pathExists manifestFile
      then fromManifestFile manifestFile
      else { };
  in
  lib.nixosSystem {
    inherit system;
    modules = [
      strataModule
      {
        nixpkgs.hostPlatform = lib.mkDefault system;
        strata = lib.recursiveUpdate manifestAttrs (sanitizeManifestAttrs strata);
      }
    ] ++ modules;
  };
in
{
  inherit
    contract
    palettePool
    themes
    assets
    seeds
    strataModule
    sanitizeManifestAttrs
    fromManifestFile
    mkStrataSystem
    ;
}
