{
  system ? builtins.currentSystem,
}:
let
  lock = builtins.fromJSON (builtins.readFile ../../flake.lock);
  pkgs = import (builtins.fetchTree lock.nodes.nixpkgs.locked) {
    inherit system;
    config = { };
    overlays = [ ];
  };
  # Tack's fetch-only lock entry is a Nix fetchTree input.
  pin = (builtins.fromJSON (builtins.readFile ./.tack/pins.lock.json)).mangohud;
  spec = (builtins.fromTOML (builtins.readFile ./.tack/pins.toml)).inputs.mangohud;
  versions = {
    "992103e4fb744897826de04ea00a2f71e7018214" = "0.8.4";
    "330c42a5956e005a4d102473f5782bb0e3d94b6f" = "0.8.3";
  };
in
assert pin.type == "git" && pin.url == "https://github.com/flightlessmango/MangoHud";
assert pin.submodules && pin ? narHash && builtins.isString pin.narHash;
assert spec.type == "fetch" && spec.submodules && spec.url == "git+${pin.url}?rev=${pin.rev}";
# Avoid pulling a separately pinned i686 MangoHud into this experiment.
(pkgs.mangohud.override { lowerBitnessSupport = false; }).overrideAttrs (_: {
  version = versions.${pin.rev};
  src = (builtins.fetchTree pin).outPath;
})
