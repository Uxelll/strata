# Tack Upstream Package Pins Verification Check (Zero-IFD, eval-only).
{ lib, pkgs }:

let
  tack = import ../nix/tack-pins.nix { inherit lib; };
  overlaid = pkgs.extend tack.overlay;
  hasMango = builtins.elem "mangohud" tack.pinNames;
  mangoPin = tack.validatedPins.mangohud;

  assertions = [
    (tack.pinNames != [ ])
    (builtins.attrNames tack.specs == tack.pinNames)
    hasMango
    (mangoPin.submodules == true)
    (overlaid.mangohud.version == "0.8.4")
    (overlaid.mangohud.pname == "mangohud")
    (builtins.isString mangoPin.narHash)
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-tack-pins" { } ''
  echo "PASS: Tack pins overlay validated (${toString (builtins.length tack.pinNames)} pin(s): ${lib.concatStringsSep ", " tack.pinNames})." > "$out"
''
