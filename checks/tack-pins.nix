# Tack Upstream Package Pins Verification Check (Zero-IFD, eval-only).
{ lib, pkgs }:

let
  tack = import ../nix/tack-pins.nix { inherit lib; };
  overlaid = pkgs.extend tack.overlay;
  hasMango = builtins.elem "mangohud" tack.pinNames;
  mangoPin = tack.validatedPins.mangohud;

  fixturePins = rev: {
    mangohud = {
      type = "git";
      url = "https://github.com/flightlessmango/MangoHud";
      rev = rev;
      narHash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
      submodules = true;
    };
  };
  fakeFetch = _: {
    outPath = "/nix/store/00000000000000000000000000000000-mangohud-source";
  };
  versionForFixture = rev:
    (pkgs.extend (tack.mkOverlay {
      pins = fixturePins rev;
      fetcher = fakeFetch;
    })).mangohud.version;

  assertions = [
    (tack.pinNames != [ ])
    (builtins.attrNames tack.specs == tack.pinNames)
    hasMango
    (mangoPin.submodules == true)
    (overlaid.mangohud.version == tack.versionFor "mangohud" mangoPin)
    (overlaid.mangohud.pname == "mangohud")
    (builtins.isString mangoPin.narHash)
    (versionForFixture "992103e4fb744897826de04ea00a2f71e7018214" == "0.8.4")
    (versionForFixture "330c42a5956e005a4d102473f5782bb0e3d94b6f" == "0.8.3")
    (versionForFixture "0123456789abcdef0123456789abcdef01234567" == "unstable-0123456")
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-tack-pins" { } ''
  echo "PASS: Tack pins overlay validated (${toString (builtins.length tack.pinNames)} pin(s): ${lib.concatStringsSep ", " tack.pinNames})." > "$out"
''
