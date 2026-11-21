# StrataOS Pure-Nix System Builder & Architectural Helpers.
{ nixpkgs, disko }:

let
  inherit (nixpkgs) lib;
  contract = import ../modules/contract.nix;
  themes = import ../modules/design/themes.nix;
  assets = import ../modules/design/assets.nix { inherit lib themes; };
  strataModule = import ./module.nix { inherit disko; };

  # Strip installer-only transient keys (`password`, `passwordHash`, `luksPassword`, `confirmDisk`) before feeding into `options.strata`.
  sanitizeManifestAttrs = raw:
    builtins.removeAttrs raw [ "password" "passwordHash" "luksPassword" "confirmDisk" ];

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
        nixpkgs.config.allowUnfree = lib.mkDefault true;
        strata = lib.recursiveUpdate manifestAttrs (sanitizeManifestAttrs strata);
      }
    ] ++ modules;
  };
in
{
  inherit
    contract
    themes
    assets
    strataModule
    sanitizeManifestAttrs
    fromManifestFile
    mkStrataSystem
    ;
}
