# Tack Upstream Package Pins Verification Check (Zero-IFD, eval-only).
{ lib, pkgs, strataLib }:

let
  tack = import ../nix/tack-pins.nix { inherit lib; };
  overlaid = pkgs.extend tack.overlay;
  fdPin = tack.validatedPins.fd;

  fakeFetch = _: {
    outPath = "/nix/store/00000000000000000000000000000000-test-source";
  };
  versionForFixture = name: rev:
    (pkgs.extend (tack.mkOverlay {
      pins.${name} = tack.validatedPins.${name} // { inherit rev; };
      fetcher = fakeFetch;
    })).${name}.version;

  sources = builtins.fromJSON (builtins.readFile ../nix/tack-sources.json) // {
    sample = { url = "https://example.invalid/sample"; submodules = true; };
  };
  lock = tack.validatedPins // {
    sample = {
      type = "git";
      inherit (sources.sample) url submodules;
      inherit (fdPin) rev narHash;
    };
  };
  inputs = tack.specs // {
    sample = { type = "fetch"; url = "git+${lock.sample.url}?rev=${lock.sample.rev}"; submodules = true; };
  };
  validate = specs: pins: import ../nix/validate-tack.nix {
    inherit lib sources;
    declaration.inputs = specs;
    lock = pins;
  };
  rejects = specs: pins: !(builtins.tryEval (validate specs pins)).success;
  invalidSample = attrs: rejects inputs (lock // { sample = lock.sample // attrs; });
  declared = builtins.mapAttrs (_: spec: spec.url) inputs;
  withDeclared = urls: lock // { "$declared" = urls; };
  fixtures = pkgs.extend (tack.mkOverlay {
    pins = tack.validatedPins;
    fetcher = fakeFetch;
  });
  usesPin = name:
    let pkg = fixtures.${name}; in
    lib.isDerivation pkg
    && pkg.version == tack.versionFor name tack.validatedPins.${name}
    && toString pkg.src == (fakeFetch null).outPath;
  sameSource = pkgs.extend (tack.mkOverlay {
    pins = { inherit (tack.validatedPins) btop; };
    fetcher = _: { outPath = pkgs.btop.src.outPath; };
  });
  selectedRev = "cccccccccccccccccccccccccccccccccccccccc";
  selected = {
    btop = {
      current = { rev = selectedRev; narHash = fdPin.narHash; };
      previous = null;
    };
  };
  selectedInfo = tack.selectedPins selected;
  selectedOverlaid = pkgs.extend (tack.mkSelectedOverlay {
    selections = selected;
    fetcher = fakeFetch;
  });
  invalidPinName = builtins.tryEval (builtins.toJSON (strataLib.mkStrataSystem {
    strata = {
      profile = "server";
      storage.disk = "/dev/vda";
      tack.pins.unknown.current = { inherit (fdPin) rev narHash; };
    };
  }).config.strata.tack.pins);

  assertions = [
    (!invalidPinName.success)
    (lib.all usesPin tack.pinNames)
    (!(selectedInfo.btop ? lastModified))
    (selectedInfo.btop.rev == selectedRev)
    (selectedInfo.btop.narHash == fdPin.narHash)
    (toString selectedOverlaid.btop.src == (fakeFetch null).outPath)
    (selectedOverlaid.btop.version == "unstable-ccccccc")
    (sameSource.btop.src.drvPath == pkgs.btop.src.drvPath)
    (fixtures.fastfetch.unwrapped.src.outPath == (fakeFetch null).outPath)
    (validate inputs (withDeclared declared) == lock)
    (rejects inputs (withDeclared (removeAttrs declared [ "sample" ])))
    (rejects inputs (withDeclared (declared // { extra = declared.sample; })))
    (rejects inputs (withDeclared (declared // { sample = declared.fd; })))
    (rejects inputs (withDeclared null))
    (validate inputs lock == lock)
    (rejects tack.specs lock)
    (rejects inputs tack.validatedPins)
    (rejects (inputs // { extra = inputs.sample; }) (lock // { extra = lock.sample; }))
    (rejects (inputs // { sample = inputs.sample // { type = "flake"; }; }) lock)
    (rejects (inputs // { sample = inputs.sample // { tag = "v{version}"; }; }) lock)
    (rejects (inputs // { sample = inputs.sample // { url = "git+https://other.invalid?rev=${fdPin.rev}"; }; })
      (lock // { sample = lock.sample // { url = "https://other.invalid"; }; }))
    (invalidSample { rev = "abcdef"; })
    (invalidSample { narHash = "sha256-invalid"; })
    (invalidSample { narHash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB="; })
    (invalidSample { submodules = false; })
    (rejects inputs (lock // { fd = fdPin // { submodules = true; }; }))
    (invalidSample { lastModified = false; })
    (invalidSample { shallow = true; })
    (tack.pinNames != [ ])
    (builtins.attrNames tack.specs == tack.pinNames)
    (builtins.elem "fd" tack.pinNames)
    ((validate inputs lock).sample.submodules == true)
    (overlaid.fd.version == tack.versionFor "fd" fdPin)
    (overlaid.fd.pname == "fd")
    (builtins.isString fdPin.narHash)
    (versionForFixture "fd" "b2a287b3993768e0ec52f0852916917f23fb2a38" == "10.5.2")
    (versionForFixture "btop" "cf1da5900b1e9eaa1c20fd7148dd812b43340b8a" == "1.4.8")
    (versionForFixture "btop" "0123456789abcdef0123456789abcdef01234567" == "unstable-0123456")
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-tack-pins" { } ''
  echo "PASS: Tack pins overlay validated (${toString (builtins.length tack.pinNames)} pin(s): ${lib.concatStringsSep ", " tack.pinNames})." > "$out"
''
