# StrataOS Pure-Nix System Builder & Architectural Helpers.
{ nixpkgs, disko }:

let
  inherit (nixpkgs) lib;
  contract = import ../modules/contract.nix;
  themes = import ../modules/design/themes.nix;
  assets = import ../modules/design/assets.nix { inherit lib themes; };
  strataModule = import ./module.nix { inherit disko; };

  # Accept older v2 manifests without forwarding retired watcher policies or installer secrets.
  sanitizeManifestAttrs = raw:
    let
      retired = contract.retiredFields;
      transient = [ "password" "passwordHash" "luksPassword" "confirmDisk" ];
    in
    lib.mapAttrs (name: value:
      if builtins.isAttrs value && builtins.hasAttr name retired
      then builtins.removeAttrs value retired.${name}
      else value
    ) (builtins.removeAttrs raw (transient ++ retired.""));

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
