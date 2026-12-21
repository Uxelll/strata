# Declarative, opt-in Tack upstream package pinning overlay for StrataOS.
#
# Reads `.tack/pins.toml` and `.tack/pins.lock.json` directly via `builtins.fetchTree`
# (no Tack binary or generated flake loader required at build time, zero IFD).
#
# Adding a new upstream-tracked package:
#   1. Run `tack add --fetch [--submodules] <name> 'git+https://github.com/<org>/<repo>?rev=<sha>'`
#   2. Add a recipe entry below mapping `<name>` to its nixpkgs override.
#   3. Roll back any broken update instantly with `tack undo`.
{ lib, root ? ../. }:
let
  lock = builtins.fromJSON (builtins.readFile (root + "/.tack/pins.lock.json"));
  specs = (builtins.fromTOML (builtins.readFile (root + "/.tack/pins.toml"))).inputs;

  validatePin = name: pin:
    let
      spec = specs.${name} or (throw "Tack pin '${name}' exists in pins.lock.json but is missing from pins.toml");
      wantSub = spec.submodules or false;
      gotSub = pin.submodules or false;
    in
    assert lib.assertMsg (pin.type == "git")
      "Tack pin '${name}': expected type = \"git\", got '${pin.type}'";
    assert lib.assertMsg (pin ? rev && builtins.isString pin.rev && pin.rev != "")
      "Tack pin '${name}': missing rev in pins.lock.json";
    assert lib.assertMsg (pin ? narHash && builtins.isString pin.narHash && pin.narHash != "")
      "Tack pin '${name}': missing narHash in pins.lock.json";
    assert lib.assertMsg (spec.type == "fetch")
      "Tack pin '${name}': expected pins.toml type = \"fetch\", got '${spec.type}'";
    assert lib.assertMsg (spec.url == "git+${pin.url}?rev=${pin.rev}")
      "Tack pin '${name}': pins.toml url '${spec.url}' does not match pins.lock.json '${pin.url}?rev=${pin.rev}'";
    assert lib.assertMsg (wantSub == gotSub)
      "Tack pin '${name}': submodules mismatch between pins.toml and pins.lock.json";
    pin;

  validatedPins = builtins.mapAttrs validatePin lock;

  # Known revision -> version labels for pins that override nixpkgs' version string.
  knownVersions = {
    mangohud = {
      "992103e4fb744897826de04ea00a2f71e7018214" = "0.8.4";
      "330c42a5956e005a4d102473f5782bb0e3d94b6f" = "0.8.3";
    };
  };

  versionFor = name: pin:
    let
      mapFor = knownVersions.${name} or { };
    in
    mapFor.${pin.rev} or "unstable-${builtins.substring 0 7 pin.rev}";

  # Per-package override recipes. Only packages present in `.tack/pins.lock.json`
  # are overridden; every other package continues coming untouched from nixpkgs.
  recipes = prev: fetcher: {
    mangohud = pin:
      (prev.mangohud.override { lowerBitnessSupport = false; }).overrideAttrs (_: {
        version = versionFor "mangohud" pin;
        src = (fetcher pin).outPath;
      });
  };

  mkOverlay = { pins, fetcher ? builtins.fetchTree }: _final: prev:
    let
      rs = recipes prev fetcher;
      applicable = lib.filterAttrs (name: _: rs ? ${name}) pins;
    in
    builtins.mapAttrs (name: pin: rs.${name} pin) applicable;

  overlay = mkOverlay { pins = validatedPins; };
in
{
  inherit overlay mkOverlay validatedPins specs versionFor;
  pinNames = builtins.attrNames validatedPins;
}
